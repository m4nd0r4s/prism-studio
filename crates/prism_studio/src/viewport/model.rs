//! The viewport's settings and what the toolbar asks of them, as plain Rust (no window): the
//! tool, the gizmo's space, snapping and its steps, shading, the grid, the projection.
//!
//! The settings live in [`crate::model::Studio`] (`studio.viewport`) so a command can change them
//! like it changes anything else, and the toolbar is built from them. What changes fast (the camera,
//! a drag in progress) does **not** live here: it is the runtime resource of `viewport/mod.rs`, so
//! a mouse move never marks the Studio changed.

use bevy::prelude::*;

use super::gizmo::{Snap, Space, Tool};

/// How the edit camera shades the scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Shading {
    /// The scene's own lights.
    #[default]
    Lit,
    /// Flat: the scene's lights are off and every surface is lit evenly.
    Unlit,
    /// The scene's lit surfaces with their triangle edges drawn over them.
    Wireframe,
}

impl Shading {
    /// Every mode, in toolbar order.
    pub const ALL: [Shading; 3] = [Shading::Lit, Shading::Unlit, Shading::Wireframe];

    /// The label.
    pub fn label(self) -> &'static str {
        match self {
            Shading::Lit => "Lit",
            Shading::Unlit => "Unlit",
            Shading::Wireframe => "Wire",
        }
    }
}

/// What a frame request frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameWhat {
    /// The selection, or the whole scene when nothing is selected (`F`).
    Selection,
    /// The whole scene (`Shift+F`).
    All,
}

/// The viewport's settings.
#[derive(Clone, Debug)]
pub struct ViewportSettings {
    /// What the left mouse does.
    pub tool: Tool,
    /// The gizmo's axes.
    pub space: Space,
    /// Snapping is on (holding `Ctrl` while dragging flips it for that drag).
    pub snap_on: bool,
    /// The snap steps.
    pub snap: Snap,
    /// Lit, unlit or wireframe.
    pub shading: Shading,
    /// The ground grid.
    pub grid: bool,
    /// An orthographic camera rather than a perspective one.
    pub orthographic: bool,
    /// The edit camera's vertical field of view, degrees (`Camera ▾`).
    pub fov_deg: f32,
    /// The edit camera's fly speed, metres per second (`Camera ▾`).
    pub fly_speed: f32,
    /// The stats overlay (entities, fps) is on (`Overlays ▾`).
    pub stats: bool,
    /// Where the edit camera looks at: new entities spawn here. The runtime mirrors it without
    /// marking the Studio changed.
    pub focus: Vec3,
    /// The image the edit camera renders to (made by the plugin; the UI shows it).
    pub image: Option<Handle<Image>>,
    /// A frame request for the runtime to take.
    pub frame_request: Option<FrameWhat>,
}

impl Default for ViewportSettings {
    fn default() -> Self {
        ViewportSettings {
            tool: Tool::Translate,
            space: Space::World,
            snap_on: false,
            snap: Snap::default(),
            shading: Shading::Lit,
            grid: true,
            orthographic: false,
            fov_deg: 50.0,
            fly_speed: 6.0,
            stats: false,
            focus: Vec3::ZERO,
            image: None,
            frame_request: None,
        }
    }
}

impl ViewportSettings {
    /// The snap to use for a drag: `Ctrl` held flips the setting for that drag.
    pub fn effective_snap(&self, ctrl: bool) -> Option<Snap> {
        (self.snap_on != ctrl).then_some(self.snap)
    }
}

/// What the toolbar and the keys ask of the viewport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ViewportCmd {
    /// Choose the tool.
    SetTool(Tool),
    /// World or local axes.
    SetSpace(Space),
    /// Turn snapping on or off.
    ToggleSnap,
    /// The move step, world units.
    SetSnapTranslate(f32),
    /// The turn step, degrees.
    SetSnapRotateDeg(f32),
    /// The scale step, a factor.
    SetSnapScale(f32),
    /// Lit, unlit or wireframe.
    SetShading(Shading),
    /// Show or hide the grid.
    ToggleGrid,
    /// Perspective or orthographic.
    ToggleProjection,
    /// `true`: orthographic, `false`: perspective (`Camera ▾`).
    SetOrthographic(bool),
    /// The field of view, degrees (`Camera ▾`).
    SetFov(f32),
    /// The fly speed, metres per second (`Camera ▾`).
    SetFlySpeed(f32),
    /// Show or hide the stats overlay (`Overlays ▾`).
    ToggleStats,
    /// Frame the selection or everything.
    Frame(FrameWhat),
}

impl ViewportSettings {
    /// Applies a command. Returns whether the toolbar must be built again: a step typed in a
    /// number field changes the value but not what the toolbar looks like (and rebuilding it would
    /// take the field from under the pointer).
    pub fn run(&mut self, cmd: ViewportCmd) -> bool {
        use ViewportCmd as C;
        match cmd {
            C::SetTool(t) => {
                let changed = self.tool != t;
                self.tool = t;
                changed
            }
            C::SetSpace(s) => {
                let changed = self.space != s;
                self.space = s;
                changed
            }
            C::ToggleSnap => {
                self.snap_on = !self.snap_on;
                true
            }
            C::SetSnapTranslate(v) => {
                self.snap.translate = v.clamp(0.001, 1000.0);
                false
            }
            C::SetSnapRotateDeg(v) => {
                self.snap.rotate = v.clamp(0.1, 180.0).to_radians();
                false
            }
            C::SetSnapScale(v) => {
                self.snap.scale = v.clamp(0.001, 10.0);
                false
            }
            C::SetShading(m) => {
                let changed = self.shading != m;
                self.shading = m;
                changed
            }
            C::ToggleGrid => {
                self.grid = !self.grid;
                true
            }
            C::ToggleProjection => {
                self.orthographic = !self.orthographic;
                true
            }
            C::SetOrthographic(o) => {
                let changed = self.orthographic != o;
                self.orthographic = o;
                changed
            }
            C::SetFov(v) => {
                self.fov_deg = v.clamp(20.0, 120.0);
                true
            }
            C::SetFlySpeed(v) => {
                self.fly_speed = v.clamp(0.5, 100.0);
                true
            }
            C::ToggleStats => {
                self.stats = !self.stats;
                true
            }
            C::Frame(w) => {
                self.frame_request = Some(w);
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_menu_settings_clamp_and_ask_for_a_rebuild() {
        let mut s = ViewportSettings::default();
        assert!(s.run(ViewportCmd::SetOrthographic(true)));
        assert!(!s.run(ViewportCmd::SetOrthographic(true)));
        s.run(ViewportCmd::SetFov(500.0));
        assert_eq!(s.fov_deg, 120.0);
        s.run(ViewportCmd::SetFlySpeed(0.0));
        assert_eq!(s.fly_speed, 0.5);
        assert!(s.run(ViewportCmd::ToggleStats) && s.stats);
    }

    #[test]
    fn ctrl_flips_snapping_for_a_drag() {
        let mut s = ViewportSettings::default();
        assert_eq!(s.effective_snap(false), None);
        assert_eq!(s.effective_snap(true), Some(Snap::default()));
        s.run(ViewportCmd::ToggleSnap);
        assert_eq!(s.effective_snap(false), Some(Snap::default()));
        assert_eq!(s.effective_snap(true), None);
    }

    #[test]
    fn steps_are_configurable_and_clamped_and_do_not_rebuild_the_toolbar() {
        let mut s = ViewportSettings::default();
        assert!(!s.run(ViewportCmd::SetSnapTranslate(0.25)));
        assert!(!s.run(ViewportCmd::SetSnapRotateDeg(45.0)));
        assert!(!s.run(ViewportCmd::SetSnapScale(0.5)));
        assert_eq!(s.snap.translate, 0.25);
        assert!((s.snap.rotate - 45f32.to_radians()).abs() < 1e-6);
        assert_eq!(s.snap.scale, 0.5);
        s.run(ViewportCmd::SetSnapTranslate(-3.0));
        assert!(s.snap.translate > 0.0, "a step of zero or less is refused");
        s.run(ViewportCmd::SetSnapRotateDeg(0.0));
        assert!(s.snap.rotate > 0.0);
    }

    #[test]
    fn tools_and_modes_report_whether_anything_changed() {
        let mut s = ViewportSettings::default();
        assert!(!s.run(ViewportCmd::SetTool(Tool::Translate)));
        assert!(s.run(ViewportCmd::SetTool(Tool::Rotate)));
        assert!(s.run(ViewportCmd::SetSpace(Space::Local)));
        assert!(s.run(ViewportCmd::SetShading(Shading::Wireframe)));
        assert!(!s.run(ViewportCmd::SetShading(Shading::Wireframe)));
        assert!(s.run(ViewportCmd::ToggleGrid) && !s.grid);
        assert!(s.run(ViewportCmd::ToggleProjection) && s.orthographic);
        s.run(ViewportCmd::Frame(FrameWhat::All));
        assert_eq!(s.frame_request, Some(FrameWhat::All));
    }
}
