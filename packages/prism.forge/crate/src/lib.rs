//! `prism.forge`: the smith's workshop in 3D. A runtime package that builds what a forge looks like and how it is worked, on top of `prism.smithing` (the bar and the judge):
//!
//! * `shape`: meshes as plain data (`Parts`) in the city's vertex-kind scheme (brick, tile, wood, light), no renderer needed;
//! * `tools`: the room, hearth, coals, flames, bellows, anvil, tub, grindstone, tongs, hammer, punch, chalk outline and lantern, in centimetres;
//! * `workpiece`: the bar as a mesh that follows every slice and strip of the sim, coloured by its heat;
//! * `hand`: the player's hand at the four stations (fire, anvil, tub, stone): pointer and keys in, sim and events out, and where things stand (`Poses`);
//! * the Gobo module `forge` with the few words of the screen.
//!
//! The game keeps the meshes on a stage (a root scaled so that one unit is one centimetre), reads `Hand::poses` each frame and puts them there; it turns the pointer into a
//! point on `Hand::plane()` and the `Event`s into sparks and shakes.
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};
use prism_smithing::Forge;

pub mod auto;
pub mod hand;
pub mod layout;
pub mod shape;
pub mod tools;
pub mod workpiece;

pub use hand::{Event, Hand, Hud, Input, Plane, Pose, Poses, Way};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Station {
    #[default]
    Fire,
    Anvil,
    Tub,
    Stone,
}

impl Station {
    pub const ALL: [Station; 4] = [Station::Fire, Station::Anvil, Station::Tub, Station::Stone];

    pub fn name(self) -> &'static str {
        match self {
            Station::Fire => "Fire",
            Station::Anvil => "Anvil",
            Station::Tub => "Tub",
            Station::Stone => "Stone",
        }
    }

    pub fn number(self) -> u8 {
        match self {
            Station::Fire => 1,
            Station::Anvil => 2,
            Station::Tub => 3,
            Station::Stone => 4,
        }
    }
}

/// The hand at work, kept by the game while the forge is open.
#[derive(Resource, Default)]
pub struct ForgeHand(pub Hand);

fn hud(ctx: &mut HostCtx) -> Hud {
    let world = ctx.world();
    world.resource::<ForgeHand>().0.hud(world.resource::<Forge>())
}

#[derive(Default)]
pub struct ForgeApi;

#[gobo::module(name = "forge", ctx = HostCtx)]
impl ForgeApi {
    /// The four stations in a row, the one at work in brackets ("1 Fire   [2 Anvil]   3 Tub   4 Stone").
    pub fn stations(ctx: &mut HostCtx) -> String {
        hud(ctx).stations
    }
    /// The heat of the hottest part as a word and degrees.
    pub fn heat(ctx: &mut HostCtx) -> String {
        hud(ctx).heat
    }
    /// The length, width and thickness of the piece against the target, with the grade as it stands.
    pub fn measures(ctx: &mut HostCtx) -> String {
        hud(ctx).measures
    }
    /// What the piece is: edge, tip, hardness, cracks (and the hammer at the anvil).
    pub fn state(ctx: &mut HostCtx) -> String {
        hud(ctx).state
    }
    /// What the mouse and keys do at this station.
    pub fn hint(ctx: &mut HostCtx) -> String {
        hud(ctx).hint
    }
    /// The last thing the iron said (a few seconds), or empty.
    pub fn said(ctx: &mut HostCtx) -> String {
        hud(ctx).said
    }
    /// The question when the player asks to finish, or empty.
    pub fn confirm(ctx: &mut HostCtx) -> String {
        hud(ctx).confirm
    }
    /// The line under the question (the keys, and a warning when the piece has no edge).
    pub fn confirm_detail(ctx: &mut HostCtx) -> String {
        hud(ctx).confirm_detail
    }
    /// How hard the hammer is charged, 0 to 100.
    pub fn charge(ctx: &mut HostCtx) -> f64 {
        ctx.world().resource::<ForgeHand>().0.charge() * 100.0
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.forge: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(ForgeApi::module());
        app.init_resource::<ForgeHand>();
    }
}

/// The text of `scripts/host.goboi`: the interface of `forge` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.forge (made by `cargo test` in crate/): the forge module.\n{}", ForgeApi::module().goboi())
}

#[cfg(test)]
mod tests;
