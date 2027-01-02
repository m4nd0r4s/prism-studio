//! `prism.motion`: a runtime package. It adds
//!
//! * the component [`Motion`], which moves a skinned humanoid with recorded clips,
//! * [`Humanoid`], [`HumanoidSkin`] and [`BoneSocket`], which make such a body from a scene,
//! * [`ChildBones`], which skins a mesh to entities of the scene that scripts move (animals, plants, machines),
//! * the Gobo host module `motion` with the event `MotionMark`, and
//! * [`PrismPackagePlugin`], the plugin the generated `prism_packages` crate adds.
//!
//! A game gives a body by its joints ([`Rig::new`]) and a mesh skinned to [`bone::NAMES`]; the rest is here.
mod api;
pub mod bone;
mod child_bones;
mod humanoid;
mod library;
mod motion;
mod rig;
mod skeleton;

pub use child_bones::ChildBones;
pub use humanoid::{BoneSocket, Humanoid, HumanoidSkin, adult};
pub use library::{Clip, Frame, Library, Mark, clip, library, SWING_LEAD};
pub use motion::{Asked, Layer, Motion, face_towards};
pub use rig::{Hold, Rig};
pub use skeleton::{Joint, MotionMark};

use bevy::prelude::*;
use bevy_gobo::GoboRuntime;

/// In `PostUpdate`, before transforms propagate. A game that moves bodies does it before this.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct MotionSet;

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.motion: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_interface(&api::types());
        scripts.add_module(api::MotionApi::module());
        app.register_type::<ChildBones>().register_type::<Humanoid>().register_type::<HumanoidSkin>().register_type::<BoneSocket>();
        app.init_asset::<bevy::mesh::skinning::SkinnedMeshInverseBindposes>()
            .init_resource::<skeleton::RestPose>()
            .add_message::<MotionMark>()
            .add_systems(
                PostUpdate,
                (child_bones::bind, humanoid::make, skeleton::add_bones, humanoid::dress, skeleton::pose, humanoid::place_sockets, api::tell_scripts)
                    .chain()
                    .in_set(MotionSet)
                    .before(TransformSystems::Propagate),
            );
    }
}

/// The text of `scripts/host.goboi`: the interface of `motion` for the language server.
pub fn interface() -> String {
    format!(
        "// The interface of prism.motion (made by `cargo test` in crate/): the motion module, its enums and its event.\n{}{}",
        api::types(),
        api::MotionApi::module().goboi()
    )
}
