//! `prism.cutscene`: a runtime package for cutscenes and trailers. A Gobo coroutine writes the timeline; this crate keeps what the
//! timeline moves.
//!
//! * the camera rig ([`Rig`]): dolly, orbit, crane, a curve to follow, an actor to follow, cuts, with easings;
//! * the actors ([`Cast`]): bodies that walk a route at a gait facing the way they go, turn, wait and play clips of `prism.motion`;
//! * the overlay: letterbox, fades, cards and subtitles drawn over the picture;
//! * the sound and music cues of the timeline (for the soundtrack of a capture);
//! * the deterministic frame capture ([`CaptureSettings`]).
//!
//! The package does not own the game's camera or bodies. A game reads [`Cinema::view`] each frame and puts its camera there, and
//! copies the pose of the actors it moves into its own state (a player, a crowd) between [`CinemaSet::Tick`] and
//! [`CinemaSet::Apply`]. A game that keeps nothing of its own can have both done here: put [`CinemaCamera`] on a camera and let the
//! cast write the `Transform` and `Motion` of the entities it is given ([`Cast::write_bodies`]).
mod actors;
mod api;
mod camera;
mod capture;
mod ease;
mod overlay;

pub use actors::{Actor, Cast, JOG, Order, RUN, SPRINT, STROLL, WALK, bearing, gait_speed, wrap};
pub use camera::{Chan, Curve, Rig, View};
pub use capture::{CaptureSettings, CaptureState};
pub use ease::Ease;
pub use overlay::{CardKind, CardState, SubtitleState};

use bevy::prelude::*;
use bevy_gobo::{GoboAudio, GoboRuntime};

/// A sound or a piece of music the timeline asked for, with when.
#[derive(Clone, Debug)]
pub struct Cue {
    pub time: f32,
    /// "sound", "music" or "stop"
    pub kind: String,
    pub name: String,
    pub volume: f32,
    pub pitch: f32,
}

/// The state of the cinema: the shot, the overlay and the log of cues.
#[derive(Resource)]
pub struct Cinema {
    /// A cutscene is running.
    pub active: bool,
    /// One ran and is over (a capture ends then).
    pub ended: bool,
    /// Seconds since `begin`.
    pub clock: f32,
    pub rig: Rig,
    /// The height of each letterbox bar, in percent of the screen height.
    pub letterbox: Chan,
    pub fade_color: [f32; 3],
    /// How much the fade covers, 0 to 1.
    pub fade: Chan,
    pub cards: Vec<CardState>,
    pub subtitle: Option<SubtitleState>,
    pub cues: Vec<Cue>,
    pub(crate) next_card: u32,
}

impl Default for Cinema {
    fn default() -> Self {
        Cinema { active: false, ended: false, clock: 0.0, rig: Rig::default(), letterbox: Chan::at(0.0), fade_color: [0.0; 3], fade: Chan::at(0.0), cards: vec![], subtitle: None, cues: vec![], next_card: 1 }
    }
}

impl Cinema {
    /// What the camera shows now.
    pub fn view(&self) -> View {
        self.rig.view()
    }

    pub fn begin(&mut self) {
        self.active = true;
        self.ended = false;
        self.clock = 0.0;
        self.cues.clear();
        self.cards.clear();
        self.subtitle = None;
    }

    pub fn end(&mut self) {
        self.active = false;
        self.ended = true;
        self.letterbox = Chan::at(0.0);
        self.fade = Chan::at(0.0);
        self.cards.clear();
        self.subtitle = None;
    }
}

/// Where the cinema moves in `PostUpdate`. A game puts its own steps between the two.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub enum CinemaSet {
    /// The camera, the actors and the overlay take one step.
    Tick,
    /// The bodies the cast was given get their pose and clips (before `prism.motion` poses them).
    Apply,
}

/// Marks a camera that the cinema places by itself (an orthographic or perspective camera, the view's `zoom` is half the height or the distance).
#[derive(Component)]
pub struct CinemaCamera;

fn tick(time: Res<Time>, mut cinema: ResMut<Cinema>, mut cast: ResMut<Cast>) {
    let dt = time.delta_secs().min(0.25);
    let cinema = &mut *cinema;
    cast.tick(dt);
    if cinema.active {
        cinema.clock += dt;
    }
    let cast = &*cast;
    cinema.rig.tick(dt, |name| cast.get(name).map(|a| a.pos));
    cinema.letterbox.tick(dt);
    cinema.fade.tick(dt);
    for c in &mut cinema.cards {
        c.age += dt;
    }
    cinema.cards.retain(|c| c.age < c.seconds);
    if let Some(s) = &mut cinema.subtitle {
        s.age += dt;
        if s.age >= s.seconds {
            cinema.subtitle = None;
        }
    }
}

/// Plays the clips asked of the actors that have a body, and, when the cast writes the bodies, puts them where the actors are.
fn apply(mut cast: ResMut<Cast>, mut bodies: Query<(Option<&mut Transform>, Option<&mut prism_motion::Motion>)>) {
    let write = cast.write_bodies;
    for actor in cast.actors.values_mut() {
        let Some(entity) = actor.entity else { continue };
        let Ok((transform, motion)) = bodies.get_mut(entity) else { continue };
        if write && actor.driving {
            if let Some(mut t) = transform {
                t.translation = actor.pos;
                t.rotation = Quat::from_rotation_y(actor.heading);
            }
        }
        if let Some(mut m) = motion {
            if write {
                m.speed = actor.speed;
                if let Some(clip) = actor.idle {
                    m.set_idle(clip, 0.0);
                }
            }
            if let Some((clip, rate, upper)) = actor.play.take() {
                let layer = if upper { prism_motion::Layer::UpperBody } else { prism_motion::Layer::Full };
                m.play(clip, layer, rate);
            }
        }
    }
}

/// A camera marked [`CinemaCamera`] follows the view while a cutscene runs.
fn drive_camera(cinema: Res<Cinema>, mut cameras: Query<(&mut Transform, Option<&mut Projection>), With<CinemaCamera>>) {
    if !cinema.active {
        return;
    }
    let v = cinema.view();
    let (sy, cy) = v.yaw.sin_cos();
    let (sp, cp) = v.pitch.sin_cos();
    let away = Vec3::new(sy * cp, sp, cy * cp);
    for (mut t, projection) in &mut cameras {
        let distance = match projection.as_deref() {
            Some(Projection::Orthographic(_)) => 80.0,
            _ => v.zoom,
        };
        *t = Transform::from_translation(v.target + away * distance).looking_at(v.target, Vec3::Y);
        if let Some(mut p) = projection {
            if let Projection::Orthographic(o) = &mut *p {
                o.scaling_mode = bevy::camera::ScalingMode::FixedVertical { viewport_height: v.zoom * 2.0 };
            }
        }
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.cutscene: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_interface(&api::types());
        scripts.add_module(api::CinemaApi::module());
        app.init_resource::<Cinema>().init_resource::<Cast>().init_resource::<CaptureState>().init_resource::<bevy::time::TimeUpdateStrategy>();
        app.configure_sets(PostUpdate, (CinemaSet::Tick, CinemaSet::Apply).chain().before(TransformSystems::Propagate).before(prism_motion::MotionSet));
        app.add_systems(PostUpdate, (tick, (overlay::sync, overlay::sync_subtitle).chain()).chain().in_set(CinemaSet::Tick));
        app.add_systems(PostUpdate, (apply, drive_camera).in_set(CinemaSet::Apply));
        app.add_systems(Last, (log_sounds, capture::capture).chain().run_if(capture::run_condition));
    }
}

/// The text of `scripts/host.goboi`: the interface of `cinema` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.cutscene (made by `cargo test` in crate/): the cinema module and its enums.\n{}{}", api::types(), api::CinemaApi::module().goboi())
}

/// Every sound and every piece of music the game asks for while a cutscene runs (from a script or from Rust) goes into the log of cues, with the time: a capture is mixed from it.
fn log_sounds(audio: Option<Res<GoboAudio>>, mut cinema: ResMut<Cinema>, mut seen: Local<u64>) {
    let Some(audio) = audio else { return };
    let new = audio.total.saturating_sub(*seen) as usize;
    *seen = audio.total;
    if !cinema.active || new == 0 {
        return;
    }
    let from = audio.played.len().saturating_sub(new);
    let time = cinema.clock;
    for p in &audio.played[from..] {
        cinema.cues.push(Cue { time, kind: if p.music { "music" } else { "sound" }.into(), name: p.path.clone(), volume: p.volume, pitch: p.pitch });
    }
}
