//! What scripts see: the module `motion`, the enums `Clip`, `Layer` and `Mark`, and the event `MotionMark`.
use crate::library::{Mark, library};
use crate::motion::{Layer, Motion};
use crate::skeleton::MotionMark;
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};
use gobo::EntityId;
use gobo::core::schema::Value;

/// `Clip` has one variant for each clip of the library.
pub fn types() -> String {
    let clips: Vec<String> = library().clips.iter().map(|c| c.script_name()).collect();
    let marks: Vec<String> = Mark::ALL.iter().map(|m| format!("{m:?}")).collect();
    format!(
        "/// The clips that come with the package.\n@module(\"motion\") enum Clip {{ {} }}\n\
         /// Which part of the body an action moves. With `UpperBody` the legs go on walking.\n@module(\"motion\") enum Layer {{ Full, UpperBody }}\n\
         /// A moment of a clip: a strike lands (`Hit`), a foot comes down, an action is over (`End`).\n@module(\"motion\") enum Mark {{ {} }}\n\
         /// Sent to the entity whose clip went by a mark.\n@event @module(\"motion\") struct MotionMark {{ mark: Mark, clip: Clip }}\n",
        clips.join(", "),
        marks.join(", ")
    )
}

fn with<R: Default>(ctx: &mut HostCtx, entity: EntityId, act: impl FnOnce(&mut Motion) -> R) -> R {
    ctx.world().get_mut::<Motion>(Entity::from_bits(entity.0)).map(|mut m| act(&mut m)).unwrap_or_default()
}

fn layer(number: i64) -> Layer {
    if number == 1 { Layer::UpperBody } else { Layer::Full }
}

pub struct MotionApi;
#[gobo::module(name = "motion", ctx = HostCtx)]
impl MotionApi {
    /// The legs follow this speed over the ground, in metres per second: they stand, walk, jog or sprint. It does not move the entity.
    pub fn move_at(ctx: &mut HostCtx, body: EntityId, speed: f64) {
        with(ctx, body, |m| m.speed = speed as f32);
    }
    /// What the body does when it neither walks nor acts.
    #[gobo(sig = "(body: Entity, clip: Clip)")]
    pub fn idle(ctx: &mut HostCtx, body: EntityId, clip: i64) {
        with(ctx, body, |m| m.set_idle(clip as usize, m.phase));
    }
    /// Does an action once, over what the body is doing. `speed` 1 is as recorded.
    #[gobo(sig = "(body: Entity, clip: Clip, layer: Layer, speed: float)")]
    pub fn play(ctx: &mut HostCtx, body: EntityId, clip: i64, on: i64, speed: f64) {
        with(ctx, body, |m| m.play(clip as usize, layer(on), speed as f32));
    }
    /// The same, but the last pose stays until `stop` or another action: a fall, a block.
    #[gobo(sig = "(body: Entity, clip: Clip, layer: Layer, speed: float)")]
    pub fn hold(ctx: &mut HostCtx, body: EntityId, clip: i64, on: i64, speed: f64) {
        with(ctx, body, |m| m.hold(clip as usize, layer(on), speed as f32));
    }
    /// Ends the action and gives the body back to walking or standing.
    pub fn stop(ctx: &mut HostCtx, body: EntityId) {
        with(ctx, body, |m| m.stop());
    }
    /// Is an action going on?
    pub fn is_acting(ctx: &mut HostCtx, body: EntityId) -> bool {
        with(ctx, body, |m| m.action().is_some())
    }
    /// Seconds a clip lasts as recorded.
    #[gobo(sig = "(clip: Clip) -> float")]
    pub fn length(_ctx: &mut HostCtx, clip: i64) -> f64 {
        library().clips.get(clip as usize).map_or(0.0, |c| c.length as f64)
    }
    /// The face follows `target`, as far as a neck turns.
    pub fn look_at(ctx: &mut HostCtx, body: EntityId, target: EntityId) {
        with(ctx, body, |m| m.look_at = Some(Entity::from_bits(target.0)));
    }
    /// The face looks ahead again.
    pub fn look_ahead(ctx: &mut HostCtx, body: EntityId) {
        with(ctx, body, |m| (m.look_at, m.face) = (None, Vec2::ZERO));
    }
    /// The face turns `yaw` to its left and `pitch` down (radians), as far as a neck does.
    pub fn look(ctx: &mut HostCtx, body: EntityId, yaw: f64, pitch: f64) {
        with(ctx, body, |m| (m.look_at, m.face) = (None, Vec2::new((yaw as f32).clamp(-1.1, 1.1), (pitch as f32).clamp(-0.6, 0.6))));
    }
    /// The left and the right hand hold on to these two (a wheel, a rope, a rail), wherever they go.
    pub fn grip(ctx: &mut HostCtx, body: EntityId, left: EntityId, right: EntityId) {
        with(ctx, body, |m| m.reach = [Some(Entity::from_bits(left.0)), Some(Entity::from_bits(right.0))]);
    }
    /// Both hands let go.
    pub fn let_go(ctx: &mut HostCtx, body: EntityId) {
        with(ctx, body, |m| m.reach = [None; 2]);
    }
    /// Also sends `MotionMark` with `StepLeft` and `StepRight`, for footsteps.
    pub fn tell_steps(ctx: &mut HostCtx, body: EntityId, on: bool) {
        with(ctx, body, |m| m.steps = on);
    }
}

fn variant(name: String) -> Value {
    Value::Enum { variant: name, fields: vec![], named: false }
}

pub(crate) fn tell_scripts(mut marks: MessageReader<MotionMark>, mut scripts: ResMut<GoboRuntime>) {
    for mark in marks.read() {
        let value = Value::Struct(vec![
            ("mark".into(), variant(format!("{:?}", mark.mark))),
            ("clip".into(), variant(library().clips[mark.clip].script_name())),
        ]);
        // no script imports the event: nobody to tell
        let _ = scripts.send_event("MotionMark", mark.entity, &value);
    }
}
