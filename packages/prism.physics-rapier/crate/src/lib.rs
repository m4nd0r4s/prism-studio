//! `prism.physics-rapier`: a runtime package. It adds
//!
//! * reflected components (`RapierBody`, `Collider`, `RapierFriction`, `RapierRestitution`, `RapierVelocity`,
//!   `RapierGroups`, `RapierCcd`, `Joint`, `KinematicCharacterController`) that show in the
//!   Studio's Add Component and Properties,
//! * the Gobo module `rapier` (raycast, shapecast, overlap, sensors, forces, `move_and_slide`,
//!   settings) and the entity events `EnterSensor`, `ExitSensor`, `CollisionStarted`,
//!   `CollisionEnded`,
//! * the named collision layers of the project's `*.layers.ron`, as the enum `rapier::Layer`,
//! * [`PrismPackagePlugin`], the plugin the generated `prism_packages` crate adds.
//!
//! The simulation is `bevy_rapier3d`'s (0.37, the release for Bevy 0.20, on Rapier 0.36).
pub mod api;
pub mod components;
pub mod debug;
pub mod events;
pub mod layers;
pub mod sync;

pub use api::{RapierApi, TYPES};
pub use components::*;
pub use layers::{RapierLayers, RapierLayersFile};

use bevy::prelude::*;
use bevy_gobo::GoboRuntime;
use bevy_rapier3d::prelude as br;

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.physics-rapier: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        // Rapier reads `GlobalTransform`; a headless app (`MinimalPlugins`) has no transform propagation yet
        if !app.is_plugin_added::<bevy::transform::TransformPlugin>() {
            app.add_plugins(bevy::transform::TransformPlugin);
        }
        if !app.is_plugin_added::<br::RapierPhysicsPlugin<br::NoUserData>>() {
            app.add_plugins(br::RapierPhysicsPlugin::<br::NoUserData>::default());
        }
        debug::add(app);
        components::register_types(app);

        // a game can insert its own `RapierLayers` first; otherwise the project's file is read
        let layers = match app.world().get_resource::<RapierLayers>() {
            Some(l) => l.clone(),
            None => layers::load(app.world()),
        };
        {
            let mut rt = app.world_mut().resource_mut::<GoboRuntime>();
            rt.add_module(RapierApi::module());
            if layers.is_empty() {
                // no layers file: no `Layer` type either, so that a project without layers can also
                // use a package that has a `Layer` of its own (prism.motion)
                rt.add_interface(&TYPES.replace("[Layer]", "[int]"));
            } else {
                rt.add_interface(&layers.goboi());
                rt.add_interface(&TYPES.replace("[Layer]", &format!("[{}]", layers.type_name())));
            }
        }
        app.insert_resource(layers);
        let caster = api::Caster::new(app.world_mut());
        app.insert_resource(caster);

        app.add_systems(
            PostUpdate,
            (
                sync::sync_bodies,
                sync::sync_colliders,
                sync::sync_surface,
                sync::sync_groups,
                sync::sync_joints,
            )
                .before(br::PhysicsSet::SyncBackend),
        )
        .add_systems(
            PostUpdate,
            events::forward_collisions.after(br::PhysicsSet::StepSimulation),
        );
    }
}

/// The text of `scripts/host.goboi`: the interface of the `rapier` module and its types for the
/// language server (the `Layer` enum has the default layer; a game's own is generated from its
/// layers file).
pub fn interface() -> String {
    format!(
        "// The interface of prism.physics-rapier (made by `cargo test` in crate/): the rapier module.\n{}{}{}",
        RapierLayers::default().goboi(),
        TYPES,
        RapierApi::module().goboi()
    )
}
