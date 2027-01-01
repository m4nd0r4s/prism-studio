//! `prism.ui-fit`: an interface drawn for one window size fits every window. The Gobo host module `ui_fit`:
//!
//! * `design(width, height)`: the size the pixels of the style sheet were meant for;
//! * `limits(least, most)`: how small and how big a pixel of the UI may get;
//! * `set_zoom(times)` / `zoom()`: what the player asked for (bigger text);
//! * `scale()`: what it comes to now.
//!
//! Until a game calls `design` nothing is changed. The size is that of what the UI is drawn on: a film made in an
//! image (prism.cutscene) gets the scale of the image, not of the window.
use bevy::prelude::*;
use bevy::ui::IsDefaultUiCamera;
use bevy_gobo::{GoboRuntime, HostCtx, ScriptSet};

#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// The size the UI was drawn for; `None`: leave the scale alone.
    pub design: Option<Vec2>,
    pub least: f32,
    pub most: f32,
    pub zoom: f32,
}
impl Default for Fit {
    fn default() -> Self {
        Self { design: None, least: 0.4, most: 4.0, zoom: 1.0 }
    }
}
impl Fit {
    /// The scale of the UI on something of this size. The zoom never makes the UI bigger than what it is drawn on
    /// by more than itself, and the limits hold for the two together.
    pub fn scale(&self, size: Vec2) -> Option<f32> {
        let d = self.design?;
        if size.min_element() < 1.0 {
            return None; // a minimised window
        }
        Some(((size / d).min_element() * self.zoom).clamp(self.least, self.most))
    }
}

fn fit(fit: Res<Fit>, mut scale: ResMut<UiScale>, cameras: Query<(&Camera, Has<IsDefaultUiCamera>)>) {
    let on = cameras.iter().filter(|(c, _)| c.is_active).filter_map(|(c, first)| Some((first, c.logical_target_size()?)));
    let Some((_, size)) = on.max_by_key(|(first, _)| *first) else { return };
    if let Some(s) = fit.scale(size)
        && (scale.0 - s).abs() > 1e-3
    {
        scale.0 = s;
    }
}

/// The `ui_fit` module: what scripts can call.
pub struct Api;
#[gobo::module(name = "ui_fit", ctx = HostCtx)]
impl Api {
    /// The size of the window, in pixels, that the sizes of the interface were meant for. From now on the interface keeps that proportion in every window.
    pub fn design(ctx: &mut HostCtx, width: f64, height: f64) {
        ctx.world().resource_mut::<Fit>().design = Some(Vec2::new(width as f32, height as f32).max(Vec2::ONE));
    }
    /// How small and how big a pixel of the interface may get (0.4 to 4 at the start).
    pub fn limits(ctx: &mut HostCtx, least: f64, most: f64) {
        let mut f = ctx.world().resource_mut::<Fit>();
        f.least = (least as f32).max(0.05);
        f.most = (most as f32).max(f.least);
    }
    /// What the player asked for, on top of the fit: 1.2 is a fifth bigger.
    pub fn set_zoom(ctx: &mut HostCtx, times: f64) {
        ctx.world().resource_mut::<Fit>().zoom = (times as f32).clamp(0.25, 4.0);
    }
    pub fn zoom(ctx: &mut HostCtx) -> f64 {
        ctx.world().resource::<Fit>().zoom as f64
    }
    /// How big one pixel of the interface is now, in pixels of the window.
    pub fn scale(ctx: &mut HostCtx) -> f64 {
        ctx.world().get_resource::<UiScale>().map_or(1.0, |s| s.0 as f64)
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.ui-fit: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        app.init_resource::<Fit>().init_resource::<UiScale>().add_systems(Update, fit.after(ScriptSet::Update));
    }
}

/// The text of `scripts/host.goboi`: the interface of `ui_fit` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.ui-fit (made by `cargo test` in crate/): the ui_fit module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_narrower_side_decides_and_the_limits_hold() {
        let mut f = Fit::default();
        assert_eq!(f.scale(Vec2::new(1280.0, 720.0)), None, "no design, no change");
        f.design = Some(Vec2::new(1500.0, 1000.0));
        assert_eq!(f.scale(Vec2::new(1500.0, 1000.0)), Some(1.0));
        assert_eq!(f.scale(Vec2::new(3000.0, 1000.0)), Some(1.0), "a wide window does not cut the height");
        assert_eq!(f.scale(Vec2::new(750.0, 1000.0)), Some(0.5), "a narrow one does not cut the width");
        f.zoom = 1.5;
        assert_eq!(f.scale(Vec2::new(1500.0, 1000.0)), Some(1.5));
        f.least = 0.6;
        assert_eq!(f.scale(Vec2::new(150.0, 100.0)), Some(0.6));
        assert_eq!(f.scale(Vec2::ZERO), None, "a minimised window keeps what it had");
    }
}
