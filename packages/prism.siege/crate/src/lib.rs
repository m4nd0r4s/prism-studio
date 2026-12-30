//! `prism.siege`: a runtime package. The rules of a night attack on a town gate, and the Gobo module `siege` that gives them to a script.
//!
//! * a **schedule** ([`rules::Schedule`], [`rules::Watch`]): the first attack is always on a night (the third), with a sign from the morning before; later ones come only when a zone has been cornered (held full) for a night and a day,
//!   with the sign a day before and the town resting between;
//! * a **plan** of waves ([`rules::Plan`]): how many attackers each wave has from the zone's phase and the hero's level, three waves a minute apart, never more than a few alive;
//! * a **gate** ([`rules::Gate`]): points, taken by whoever is at it, mended later, never below a floor (the town does not fall);
//! * a **raid** ([`rules::Raid`]): the seconds of the waves, and how many wait for room.
//!
//! The package knows nothing of boars, guards or walls: who attacks, who defends and what a point of the gate looks like stay the game's.
pub mod rules;

use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};
use rules::{Call, Gate, Plan, Raid, Schedule, Watch};

/// What the siege remembers. One per game.
#[derive(Resource, Default)]
pub struct Siege {
    pub schedule: Schedule,
    pub plan: Plan,
    pub gate: Gate,
    pub watch: Watch,
    raid: Option<Raid>,
    /// The call the last `observe` made: "sign" or "attack" and why.
    why: String,
}

fn siege(ctx: &mut HostCtx) -> Mut<'_, Siege> {
    ctx.world().resource_mut::<Siege>()
}

/// The module `siege`: what scripts can call.
pub struct Api;
#[gobo::module(name = "siege", ctx = HostCtx)]
impl Api {
    /// The schedule: the night of the first attack (the town's day number), the hour it comes, the hour of the day before the sign goes up, how full a zone must be to count as cornered (0 to 1), the hours it must be held and the days the town rests between two attacks.
    pub fn schedule(ctx: &mut HostCtx, first_night: i64, hour: f64, eve_from: f64, cornered: f64, held: f64, rest: i64) {
        siege(ctx).schedule = Schedule { first_night: first_night.max(1) as u32, hour: hour as f32, eve_from: eve_from as f32, cornered: cornered as f32, held: held as f32, rest: rest.max(0) as u32 };
    }
    /// The plan of the waves: how many waves, the seconds between them, the base size, what each phase of the zone adds, the levels of the hero for one more, the most alive at once, the level under which a wave is small and how small.
    pub fn plan(ctx: &mut HostCtx, waves: i64, gap: f64, base: i64, per_phase: i64, level_div: i64, cap: i64, min_level: i64, small: i64) {
        siege(ctx).plan = Plan { waves: waves.max(1) as u32, gap: gap as f32, base: base.max(0) as u32, per_phase: per_phase.max(0) as u32, level_div: level_div.max(1) as u32, cap: cap.max(1) as u32, min_level: min_level.max(0) as u32, small: small.max(1) as u32 };
    }
    /// How many attackers a wave has for the phase of the zone (0 calm to 3 deepest) and the level of the hero.
    pub fn count(ctx: &mut HostCtx, phase: i64, level: i64) -> i64 {
        siege(ctx).plan.count(phase.max(0) as u32, level.max(0) as u32) as i64
    }
    /// Looks at the clock (the day, the hour) and at how full the fullest zone is (0 to 1): "" (nothing), "sign" (put the sign up) or "attack" (it begins; call `begin`). `why` says which.
    pub fn observe(ctx: &mut HostCtx, day: i64, hour: f64, worst: f64) -> String {
        let mut s = siege(ctx);
        let s = &mut *s;
        match s.watch.observe(&s.schedule, day.max(1) as u32, hour as f32, worst as f32) {
            Some(Call::Sign { why }) => {
                s.why = why.to_string();
                "sign".into()
            }
            Some(Call::Attack { why }) => {
                s.why = why.to_string();
                "attack".into()
            }
            None => String::new(),
        }
    }
    /// Why the last call was made: "first" (the sure night) or "cornered".
    pub fn why(ctx: &mut HostCtx) -> String {
        siege(ctx).why.clone()
    }
    /// The attack starts on this day: it is counted, the sign comes down, a raid of the plan begins and the gate is whole.
    pub fn begin(ctx: &mut HostCtx, day: i64) {
        let mut s = siege(ctx);
        s.watch.began(day.max(1) as u32);
        s.raid = Some(Raid::new(s.plan.clone()));
    }
    /// Is the sign up (an attack is coming)?
    pub fn signed(ctx: &mut HostCtx) -> bool {
        siege(ctx).watch.signed
    }
    /// How many attacks the town has had, and the day of the last.
    pub fn attacks(ctx: &mut HostCtx) -> i64 {
        siege(ctx).watch.attacks as i64
    }
    pub fn last_day(ctx: &mut HostCtx) -> i64 {
        siege(ctx).watch.last_day as i64
    }
    /// Takes back what a save kept: the attacks and the day of the last.
    pub fn restore(ctx: &mut HostCtx, attacks: i64, last_day: i64) {
        siege(ctx).watch.restore(attacks.max(0) as u32, last_day.max(0) as u32);
    }
    /// Is a raid going on?
    pub fn active(ctx: &mut HostCtx) -> bool {
        siege(ctx).raid.is_some()
    }
    /// Advances the raid by `dt` seconds. The index of a wave that is due now (0, 1, 2), or -1.
    pub fn tick(ctx: &mut HostCtx, dt: f64) -> i64 {
        match siege(ctx).raid.as_mut().and_then(|r| r.tick(dt as f32)) {
            Some(i) => i as i64,
            None => -1,
        }
    }
    /// Seconds since the raid began, and the waves released.
    pub fn time(ctx: &mut HostCtx) -> f64 {
        siege(ctx).raid.as_ref().map_or(0.0, |r| r.time as f64)
    }
    pub fn released(ctx: &mut HostCtx) -> i64 {
        siege(ctx).raid.as_ref().map_or(0, |r| r.released as i64)
    }
    /// `count` more attackers must come.
    pub fn queue(ctx: &mut HostCtx, count: i64) {
        if let Some(r) = siege(ctx).raid.as_mut() {
            r.pending += count.max(0) as u32;
        }
    }
    /// How many may come out now, with `alive` already there (they leave the line).
    pub fn take(ctx: &mut HostCtx, alive: i64) -> i64 {
        siege(ctx).raid.as_mut().map_or(0, |r| r.take(alive.max(0) as u32) as i64)
    }
    /// How many are waiting for room.
    pub fn waiting(ctx: &mut HostCtx) -> i64 {
        siege(ctx).raid.as_ref().map_or(0, |r| r.pending as i64)
    }
    /// Every wave is out and nobody waits.
    pub fn exhausted(ctx: &mut HostCtx) -> bool {
        siege(ctx).raid.as_ref().is_none_or(|r| r.exhausted())
    }
    /// The raid is over.
    pub fn end(ctx: &mut HostCtx) {
        siege(ctx).raid = None;
    }
    /// A gate of `max` points that never goes below `floor`, whole.
    pub fn gate(ctx: &mut HostCtx, max: f64, floor: f64) {
        siege(ctx).gate = Gate::new(max as f32, floor as f32);
    }
    pub fn gate_points(ctx: &mut HostCtx) -> f64 {
        siege(ctx).gate.points as f64
    }
    pub fn gate_max(ctx: &mut HostCtx) -> f64 {
        siege(ctx).gate.max as f64
    }
    /// 0 to 1.
    pub fn gate_fraction(ctx: &mut HostCtx) -> f64 {
        siege(ctx).gate.fraction() as f64
    }
    /// "whole", "scratched" or "broken".
    pub fn gate_state(ctx: &mut HostCtx) -> String {
        siege(ctx).gate.state().word().into()
    }
    /// Takes points off the gate (never under the floor). What was really taken.
    pub fn gate_hurt(ctx: &mut HostCtx, amount: f64) -> f64 {
        siege(ctx).gate.hurt(amount as f32) as f64
    }
    pub fn gate_mend(ctx: &mut HostCtx, amount: f64) {
        siege(ctx).gate.mend(amount as f32);
    }
    /// Puts the points as they were (a save).
    pub fn gate_set(ctx: &mut HostCtx, points: f64) {
        let mut s = siege(ctx);
        s.gate.points = (points as f32).clamp(s.gate.floor, s.gate.max);
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.siege: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(Api::module());
        app.init_resource::<Siege>();
    }
}

/// The text of `scripts/host.goboi`: the interface of `siege` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.siege (made by `cargo test` in crate/): the siege module.\n{}", Api::module().goboi())
}
