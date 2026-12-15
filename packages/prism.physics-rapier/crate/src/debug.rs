//! The debug draw: Rapier's own colliders, joints and contacts as gizmos over the game. Off at
//! start; `rapier::debug_draw(true)` turns it on, and so does `PRISM_RAPIER_DEBUG=1` in the
//! environment of the game (the Studio's Play can set it).
use bevy::prelude::*;
use bevy_rapier3d::prelude as br;

/// Turns the debug draw on or off. It only exists in a game with a window (gizmos).
pub fn set_debug(world: &mut World, on: bool) {
    match world.get_resource_mut::<br::DebugRenderContext>() {
        Some(mut c) => c.enabled = on,
        None => warn!("prism.physics-rapier: no debug draw in this game (no window or gizmos)"),
    }
}

pub fn debug_enabled(world: &World) -> bool {
    world
        .get_resource::<br::DebugRenderContext>()
        .is_some_and(|c| c.enabled)
}

/// Adds Rapier's debug renderer when the app can draw gizmos.
pub fn add(app: &mut App) {
    if !app.is_plugin_added::<bevy::gizmos::GizmoPlugin>() {
        return;
    }
    app.add_plugins(br::RapierDebugRenderPlugin::default());
    let on = std::env::var("PRISM_RAPIER_DEBUG").is_ok_and(|v| v != "0" && !v.is_empty());
    set_debug(app.world_mut(), on);
}
