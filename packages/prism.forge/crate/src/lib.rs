//! `prism.forge`: the smith's workshop in 3D. A runtime package that builds what a forge looks like and how it is worked, on top of `prism.smithing` (the bar and the judge):
//!
//! * `shape`: meshes as plain data (`Parts`) in the city's vertex-kind scheme (brick, tile, wood, light), no renderer needed;
//! * `tools`: the room, hearth, coals, flames, bellows, anvil, tub, grindstone, tongs, hammer, punch, chalk outline and lantern, in centimetres;
//! * `workpiece`: the bar as a mesh that follows every slice and strip of the sim, coloured by its heat;
//! * `hand`: the player's hand at the four stations (fire, anvil, tub, stone): pointer and keys in, sim and events out, and where things stand (`Poses`);
//! * the Gobo module `forge` with the few words of the screen.
//!
//! The flames are cards (`tools::flame_cards`) for a game's flame shader, and the aim ring a quad (`tools::aim_quad`) for its ring shader: the package says where, how big and in what way (`Poses::ring`), the game paints.
//!
//! The game keeps the meshes on a stage (a root scaled so that one unit is one centimetre), reads `Hand::poses` each frame and puts them there; it turns the pointer into a
//! point on `Hand::plane()` and the `Event`s into sparks and shakes.
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};
use prism_smithing::Forge;

pub mod auto;
pub mod bench;
pub mod hand;
pub mod layout;
pub mod shape;
pub mod tools;
pub mod workpiece;

pub use hand::{Event, Fit, Hand, Hud, Input, Measure, Plane, Pose, Poses, Ring, RingKind, Step, Way};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Station {
    #[default]
    Fire,
    Anvil,
    Tub,
    Stone,
    /// The bench where the haft is carved from a billet of wood.
    Haft,
    /// The bench where the head is mounted on the haft, wedged and tried on the dummy.
    Mount,
}

impl Station {
    pub const ALL: [Station; 6] = [Station::Fire, Station::Anvil, Station::Tub, Station::Stone, Station::Haft, Station::Mount];

    pub fn name(self) -> &'static str {
        match self {
            Station::Fire => "Fire",
            Station::Anvil => "Anvil",
            Station::Tub => "Tub",
            Station::Stone => "Stone",
            Station::Haft => "Haft",
            Station::Mount => "Mount",
        }
    }

    pub fn number(self) -> u8 {
        match self {
            Station::Fire => 1,
            Station::Anvil => 2,
            Station::Tub => 3,
            Station::Stone => 4,
            Station::Haft => 5,
            Station::Mount => 6,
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
    /// The station at work: 0 fire, 1 anvil, 2 tub, 3 stone, 4 haft bench, 5 mounting.
    pub fn station(ctx: &mut HostCtx) -> i64 {
        hud(ctx).station as i64
    }
    /// The name of a station by its number ("Fire", "Anvil", "Tub", "Stone").
    pub fn station_name(_ctx: &mut HostCtx, number: i64) -> String {
        Station::ALL.get(number.max(0) as usize).map_or(String::new(), |s| s.name().to_string())
    }
    /// The heat of the hottest part as a word and degrees ("Cherry  875°").
    pub fn heat(ctx: &mut HostCtx) -> String {
        hud(ctx).heat
    }
    /// The grade of the piece as it stands and its score ("Plain 48").
    pub fn grade(ctx: &mut HostCtx) -> String {
        hud(ctx).grade
    }
    /// The name of a measure of the card: 0 length, 1 width, 2 thickness.
    pub fn measure_name(ctx: &mut HostCtx, which: i64) -> String {
        hud(ctx).measures.get(which.max(0) as usize).map_or(String::new(), |m| m.name.to_string())
    }
    /// A measure of the piece against the target, in cm ("9.2 / 22.0").
    pub fn measure(ctx: &mut HostCtx, which: i64) -> String {
        hud(ctx).measures.get(which.max(0) as usize).map_or(String::new(), |m| m.text())
    }
    /// What the piece is: edge, tip, hardness, cracks.
    pub fn state(ctx: &mut HostCtx) -> String {
        hud(ctx).state
    }
    /// One line of what the mouse and keys do at this station.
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
    /// How steady the hand is on the ring, 0 to 100 (the smith's level, Strength and Dexterity only help).
    pub fn steady(ctx: &mut HostCtx) -> f64 {
        hud(ctx).steady
    }
    /// The heat under which iron is cold for a blow (degrees): a trained smith's line is lower.
    pub fn cold_line(ctx: &mut HostCtx) -> f64 {
        hud(ctx).cold_line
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
