//! `prism.smithing`: a bar of metal worked by hand. A runtime package with no screen of its own:
//!
//! * `bar`: the metal as `84 x 16` pieces that keep their volume: hammer blows (flat, cross-peen, straight-peen, on the edge, on the horn), punch, heat and cooling, quenching,
//!   tempering, the grinding stone; no dice, the same blows give the same piece;
//! * `judge`: what the bar is once forged (length, weight, balance, edge, firmness, cracks) and a quality from 0 to 1 with its grade name;
//! * `draw`: the bar on a `prism_sheets::Sheet` (from above and from the side, coloured by heat, with the outline of the target);
//! * `Forge`, the resource a game keeps while someone works (the bar, the target, the fire), and the Gobo module `smith`.
//!
//! A game shows the sheet, turns pointer and keys into `Forge::strike`/`quench`/`grind`/`step`, and when the player is done asks `judge::measure`.
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};

pub mod bar;
pub mod draw;
pub mod fit;
pub mod judge;
pub mod lay;
pub mod repair;
pub mod skill;
pub mod wood;

pub use bar::{Bar, FACES, M, N};
pub use lay::{Gave, Laid, Lay};
pub use draw::{Ghost, View, heat_colour, oxide_colour};
pub use judge::{Notes, Reading, grade, measure, temper_note, temper_word};

/// The temperature of a fire without air, and what the bellows add at most.
pub const FIRE_BASE: f64 = 930.0;
pub const FIRE_BELLOWS: f64 = 440.0;

/// One piece being forged: the bar, the shape it should reach and the fire.
#[derive(Resource)]
pub struct Forge {
    pub bar: Bar,
    pub ghost: Ghost,
    pub fire_heat: f64,
    /// How hard the bellows have been worked (0 to 1).
    pub bellows: f64,
    pub elapsed: f64,
    /// The fuel of the fire: 0 plain wood, 1 fine charcoal, which burns hotter and cools slower (a steadier fire).
    pub fuel: f64,
    /// The bar is held high over the coals, in the warm air above the fire instead of in it: it takes a low heat (straw, bronze, blue) and never more, which is how a hardened piece is tempered.
    pub tempering: bool,
}

impl Default for Forge {
    fn default() -> Self {
        Forge::new(Bar::new(10.0, 2.0, 1.0), Ghost::default())
    }
}

impl Forge {
    pub fn new(bar: Bar, ghost: Ghost) -> Forge {
        Forge { bar, ghost, fire_heat: FIRE_BASE, bellows: 0.0, elapsed: 0.0, fuel: 0.0, tempering: false }
    }

    /// Time passes. `fire`: the part of the bar (cm from its end) that lies in the fire, if any; `blowing`: the bellows are being worked.
    pub fn step(&mut self, dt: f64, fire: Option<(f64, f64)>, blowing: bool) {
        self.bellows = if blowing { (self.bellows + dt * 3.2).min(1.0) } else { (self.bellows - dt * 0.9).max(0.0) };
        let goal = FIRE_BASE * (1.0 + 0.06 * self.fuel) + self.bellows * FIRE_BELLOWS;
        let rate = if self.bellows > 0.5 { 0.5 } else { 0.22 };
        let rate = if goal < self.fire_heat { rate * (1.0 - 0.5 * self.fuel) } else { rate };
        self.fire_heat += (goal - self.fire_heat) * (1.0 - (-rate * dt).exp());
        let speed = if fire.is_some() { 1.25 } else { 0.9 };
        // held high, the bar meets only the warm air over the coals: 250 degrees, 450 with the bellows (straw to blue is between)
        let heat = if self.tempering { 250.0 + 200.0 * self.bellows } else { self.fire_heat };
        self.bar.pass(dt * speed, fire.map(|(a, b)| (heat, a, b)));
        self.elapsed += dt;
    }

    /// The word for the colour of the hottest part, for those who cannot tell colours apart.
    pub fn heat_word(t: f64) -> &'static str {
        match t {
            t if t < 180.0 => "cold",
            t if t < 270.0 => "straw",
            t if t < 360.0 => "purple-blue",
            t if t < 450.0 => "cold",
            t if t < 650.0 => "dull red",
            t if t < 780.0 => "red",
            t if t < 900.0 => "cherry",
            t if t < 1050.0 => "orange",
            t if t < 1220.0 => "yellow",
            _ => "white, it burns",
        }
    }

    pub fn reading(&self) -> Reading {
        measure(&self.bar)
    }
}

#[derive(Default)]
pub struct SmithApi;

#[gobo::module(name = "smith", ctx = HostCtx)]
impl SmithApi {
    /// The length of the piece being forged, in cm.
    pub fn length(ctx: &mut HostCtx) -> f64 {
        ctx.world().resource::<Forge>().bar.length()
    }
    /// Its weight in grams.
    pub fn weight(ctx: &mut HostCtx) -> f64 {
        ctx.world().resource::<Forge>().reading().weight
    }
    /// The quality of the piece as it is now, 0 to 100.
    pub fn quality(ctx: &mut HostCtx) -> f64 {
        ctx.world().resource::<Forge>().reading().quality * 100.0
    }
    /// The name of the grade that quality earns ("Crude", "Plain", "Fine", "Masterwork").
    pub fn grade(ctx: &mut HostCtx) -> String {
        grade(ctx.world().resource::<Forge>().reading().quality).to_string()
    }
    /// The temperature of the hottest part, in degrees.
    pub fn hottest(ctx: &mut HostCtx) -> f64 {
        ctx.world().resource::<Forge>().bar.hottest()
    }
    /// The word of a temperature ("cold", "dull red", "red", "cherry", "orange", "yellow", "white, it burns").
    pub fn heat_word(_ctx: &mut HostCtx, degrees: f64) -> String {
        Forge::heat_word(degrees).to_string()
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.smithing: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(SmithApi::module());
        app.init_resource::<Forge>();
    }
}

/// The text of `scripts/host.goboi`: the interface of `smith` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.smithing (made by `cargo test` in crate/): the smith module.\n{}", SmithApi::module().goboi())
}

#[cfg(test)]
mod tests;
