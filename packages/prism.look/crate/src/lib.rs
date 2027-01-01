//! `prism.look`: looking round with the mouse. The Gobo host module `look`:
//!
//! * `grab()` / `release()`: the pointer is held in the window and not drawn, or free again;
//! * `delta()`: how far the mouse went this frame, zero while the pointer is free;
//! * `set_fov(degrees)` / `fov()`: the lens of the 3D camera (binoculars, aiming).
//!
//! The window that loses the focus always gives the pointer back; it is held again when the focus returns.
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use bevy_gobo::{GoboRuntime, HostCtx, ScriptSet};
use gobo::core::schema::Value;

/// What the game asked for, and what is so.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub wanted: bool,
    pub held: bool,
}

fn hold_pointer(mut look: ResMut<Look>, mut windows: Query<(&Window, &mut CursorOptions), With<PrimaryWindow>>) {
    let Ok((window, mut cursor)) = windows.single_mut() else { return };
    // played from outside (prism.playtest): the mouse is not the one on the desk, which stays free
    let outside = std::env::var_os("PRISM_PLAYTEST").is_some_and(|d| !d.is_empty());
    let hold = look.wanted && (window.focused || outside);
    if look.held != hold {
        look.held = hold;
    }
    if outside {
        return;
    }
    let mode = if hold { CursorGrabMode::Locked } else { CursorGrabMode::None };
    if cursor.grab_mode != mode {
        cursor.grab_mode = mode;
        cursor.visible = !hold;
    }
}

fn out(v: Vec2) -> Value {
    Value::Vec(vec![v.x as f64, v.y as f64])
}

/// The `look` module: what scripts can call.
pub struct Api;
#[gobo::module(name = "look", ctx = HostCtx)]
impl Api {
    /// Holds the pointer in the window and hides it (from the end of this frame, while the window has the focus).
    pub fn grab(ctx: &mut HostCtx) {
        ctx.world().resource_mut::<Look>().wanted = true;
    }
    /// Gives the pointer back, for a menu.
    pub fn release(ctx: &mut HostCtx) {
        ctx.world().resource_mut::<Look>().wanted = false;
    }
    /// Whether the pointer is held now.
    pub fn held(ctx: &mut HostCtx) -> bool {
        ctx.world().resource::<Look>().held
    }
    /// How far the mouse went this frame in pixels (x right, y down); zero while the pointer is free.
    #[gobo(values, sig = "() -> Vec2")]
    pub fn delta(ctx: &mut HostCtx) -> Value {
        let world = ctx.world();
        let held = world.resource::<Look>().held;
        out(world.get_resource::<AccumulatedMouseMotion>().filter(|_| held).map_or(Vec2::ZERO, |m| m.delta))
    }
    /// The size of the window in the pixels of `input::mouse_position` and of the UI.
    #[gobo(values, sig = "() -> Vec2")]
    pub fn window(ctx: &mut HostCtx) -> Value {
        let world = ctx.world();
        out(world.query_filtered::<&Window, With<PrimaryWindow>>().iter(world).next().map_or(Vec2::ONE, |w| w.size()))
    }
    /// The vertical field of view of the 3D cameras, in degrees (kept within 1 to 170).
    pub fn set_fov(ctx: &mut HostCtx, degrees: f64) {
        let world = ctx.world();
        let fov = (degrees as f32).clamp(1.0, 170.0).to_radians();
        for mut p in world.query_filtered::<&mut Projection, With<Camera3d>>().iter_mut(world) {
            if matches!(&*p, Projection::Perspective(l) if (l.fov - fov).abs() > 1e-5)
                && let Projection::Perspective(l) = &mut *p
            {
                l.fov = fov;
            }
        }
    }
    /// The vertical field of view of the 3D camera, in degrees (0 without a perspective camera).
    pub fn fov(ctx: &mut HostCtx) -> f64 {
        let world = ctx.world();
        world
            .query_filtered::<&Projection, With<Camera3d>>()
            .iter(world)
            .find_map(|p| if let Projection::Perspective(l) = p { Some(l.fov.to_degrees() as f64) } else { None })
            .unwrap_or(0.0)
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.look: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        app.init_resource::<Look>().add_systems(Update, hold_pointer.after(ScriptSet::Update));
    }
}

/// The text of `scripts/host.goboi`: the interface of `look` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.look (made by `cargo test` in crate/): the look module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_is_held_only_with_the_focus() {
        let mut app = App::new();
        app.init_resource::<Look>().add_systems(Update, hold_pointer);
        let w = app.world_mut().spawn((Window { focused: true, ..default() }, CursorOptions::default(), PrimaryWindow)).id();
        let state = |app: &mut App| {
            app.update();
            let c = app.world().get::<CursorOptions>(w).unwrap();
            (c.grab_mode, c.visible, app.world().resource::<Look>().held)
        };
        assert_eq!(state(&mut app), (CursorGrabMode::None, true, false));
        app.world_mut().resource_mut::<Look>().wanted = true;
        assert_eq!(state(&mut app), (CursorGrabMode::Locked, false, true));
        app.world_mut().get_mut::<Window>(w).unwrap().focused = false;
        assert_eq!(state(&mut app), (CursorGrabMode::None, true, false));
        app.world_mut().get_mut::<Window>(w).unwrap().focused = true;
        assert_eq!(state(&mut app), (CursorGrabMode::Locked, false, true));
    }
}
