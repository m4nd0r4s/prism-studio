//! The viewport's settings and what the toolbar asks of them, as plain Rust (no window): the
//! tool, the gizmo's space, snapping and its steps, shading, the grid, the projection.
//!
//! The settings live in [`crate::model::Studio`] (`studio.viewport`) so a command can change them
//! like it changes anything else, and the toolbar is built from them. What changes fast (the camera,
//! a drag in progress) does **not** live here: it is the runtime resource of `viewport/mod.rs`, so
//! a mouse move never marks the Studio changed.

use std::collections::BTreeMap;

use bevy::prelude::*;
use prism_studio_core::show::ShowFile;

use super::gizmo::{Snap, Space, Tool};
use crate::ext_ui::ExtCmd;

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

/// What the Show menu's *Viewport* section switches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShowItem {
    /// The ground grid and the axes.
    Grid,
    /// The icons of entities that have no mesh and are not a light or a camera.
    Icons,
    /// The cameras' frustums.
    Cameras,
    /// The lights' icons and arrows.
    Lights,
    /// The entity count.
    Stats,
}

/// A side of the axis gizmo: the camera looks at the scene from there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewDir {
    /// From +X (Right).
    PosX,
    /// From -X (Left).
    NegX,
    /// From +Y (Top).
    PosY,
    /// From -Y (Bottom).
    NegY,
    /// From +Z (Front).
    PosZ,
    /// From -Z (Back).
    NegZ,
}

impl ViewDir {
    /// Every side.
    pub const ALL: [ViewDir; 6] = [
        ViewDir::PosX,
        ViewDir::NegX,
        ViewDir::PosY,
        ViewDir::NegY,
        ViewDir::PosZ,
        ViewDir::NegZ,
    ];

    /// The axis the ball sits on (unit vector, world).
    pub fn axis(self) -> Vec3 {
        match self {
            ViewDir::PosX => Vec3::X,
            ViewDir::NegX => Vec3::NEG_X,
            ViewDir::PosY => Vec3::Y,
            ViewDir::NegY => Vec3::NEG_Y,
            ViewDir::PosZ => Vec3::Z,
            ViewDir::NegZ => Vec3::NEG_Z,
        }
    }

    /// The name of the view.
    pub fn label(self) -> &'static str {
        match self {
            ViewDir::PosX => "Right",
            ViewDir::NegX => "Left",
            ViewDir::PosY => "Top",
            ViewDir::NegY => "Bottom",
            ViewDir::PosZ => "Front",
            ViewDir::NegZ => "Back",
        }
    }

    /// `x`, `y` or `z`, and whether it is the positive side.
    pub fn id(self) -> &'static str {
        match self {
            ViewDir::PosX => "px",
            ViewDir::NegX => "nx",
            ViewDir::PosY => "py",
            ViewDir::NegY => "ny",
            ViewDir::PosZ => "pz",
            ViewDir::NegZ => "nz",
        }
    }
}

/// A button the packs put in the viewport bar: a viewport tool that is relevant now, the active one,
/// or a command with a toolbar glyph.
#[derive(Clone, Debug, PartialEq)]
pub struct PackButton {
    /// The test id (`ext.<package>.tool.<tool>`).
    pub id: String,
    /// The name: the tooltip, and the text of a button without a glyph.
    pub title: String,
    /// What the package asked for (`brush`, `grid`, ...), if it did.
    pub glyph: Option<String>,
    /// The tool is the active one.
    pub active: bool,
    /// What a click does.
    pub cmd: ExtCmd,
}

/// The layers one package registered, for its section of the Show menu.
#[derive(Clone, Debug, PartialEq)]
pub struct PackSection {
    /// The package id.
    pub ext: String,
    /// The section's title.
    pub name: String,
    /// `(layer id, title, shown by default)`.
    pub layers: Vec<(String, String, bool)>,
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
    /// The edit camera's vertical field of view, degrees (the axis gizmo's camera menu).
    pub fov_deg: f32,
    /// The edit camera's fly speed, metres per second (the axis gizmo's camera menu).
    pub fly_speed: f32,
    /// The stats overlay (the entity count) is on (Show).
    pub stats: bool,
    /// Icons of entities with no mesh are drawn (Show).
    pub icons: bool,
    /// The cameras' frustums are drawn (Show).
    pub cameras: bool,
    /// The lights' icons are drawn (Show).
    pub lights: bool,
    /// Icons and the packs' layers draw only what belongs to the selection (Show).
    pub only_selected: bool,
    /// Show's "Hide all" (`G`): everything of Show is off until it is turned off again. Not saved.
    pub hide_all: bool,
    /// The packs' layers, `package id/layer id`, shown or hidden; a layer that is not here has the
    /// default its package registered.
    pub layers: BTreeMap<String, bool>,
    /// The layers the packs registered now (mirrored by the extension host).
    pub pack_sections: Vec<PackSection>,
    /// The packs' buttons for the bar now (mirrored by the extension host).
    pub pack_buttons: Vec<PackButton>,
    /// Prism's pixel inspector card may open (Show, Developer). Off at every start: a click on the
    /// scene never opens it by accident.
    pub pixel_inspector: bool,
    /// The snap steps' popover is open.
    pub snap_open: bool,
    /// An axis click for the runtime to take: the camera turns to look from that side.
    pub view_request: Option<ViewDir>,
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
            icons: true,
            cameras: true,
            lights: true,
            only_selected: false,
            hide_all: false,
            layers: BTreeMap::new(),
            pack_sections: Vec::new(),
            pack_buttons: Vec::new(),
            pixel_inspector: false,
            snap_open: false,
            view_request: None,
            focus: Vec3::ZERO,
            image: None,
            frame_request: None,
        }
    }
}

impl ViewportSettings {
    /// Whether one of the Studio's own Show items is drawn ("Hide all" turns them all off).
    pub fn shows(&self, item: ShowItem) -> bool {
        !self.hide_all
            && match item {
                ShowItem::Grid => self.grid,
                ShowItem::Icons => self.icons,
                ShowItem::Cameras => self.cameras,
                ShowItem::Lights => self.lights,
                ShowItem::Stats => self.stats,
            }
    }

    /// Whether a package's layer is drawn: its switch (or the default it registered), and not
    /// "Hide all".
    pub fn layer_shown(&self, key: &str) -> bool {
        if self.hide_all {
            return false;
        }
        self.layer_on(key)
    }

    /// The layer's own switch, ignoring "Hide all".
    pub fn layer_on(&self, key: &str) -> bool {
        self.layers.get(key).copied().unwrap_or_else(|| {
            self.pack_sections
                .iter()
                .flat_map(|s| s.layers.iter().map(move |l| (&s.ext, l)))
                .find(|(e, l)| format!("{e}/{}", l.0) == key)
                .is_some_and(|(_, l)| l.2)
        })
    }

    /// The part the project remembers (`.prism/show.ron`).
    pub fn to_file(&self) -> ShowFile {
        ShowFile {
            grid: self.grid,
            icons: self.icons,
            cameras: self.cameras,
            lights: self.lights,
            stats: self.stats,
            only_selected: self.only_selected,
            layers: self.layers.clone(),
        }
    }

    /// Takes what a project remembered.
    pub fn apply_file(&mut self, f: &ShowFile) {
        self.grid = f.grid;
        self.icons = f.icons;
        self.cameras = f.cameras;
        self.lights = f.lights;
        self.stats = f.stats;
        self.only_selected = f.only_selected;
        self.layers = f.layers.clone();
        self.hide_all = false;
    }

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
    /// Show or hide one of the Show menu's own things.
    ToggleShow(ShowItem),
    /// Show's "Only selected".
    ToggleOnlySelected,
    /// Show's "Hide all" (`G`).
    ToggleHideAll,
    /// Show or hide Prism's pixel inspector card (Show, Developer).
    TogglePixelInspector,
    /// Open or close the snap steps' popover.
    ToggleSnapPopover,
    /// Close the snap steps' popover.
    CloseSnapPopover,
    /// Look at the scene from a side of the axis gizmo.
    AlignView(ViewDir),
    /// Perspective or orthographic.
    ToggleProjection,
    /// `true`: orthographic, `false`: perspective (the axis gizmo's camera menu).
    SetOrthographic(bool),
    /// The field of view, degrees (the axis gizmo's camera menu).
    SetFov(f32),
    /// The fly speed, metres per second (the axis gizmo's camera menu).
    SetFlySpeed(f32),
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
            C::ToggleShow(item) => {
                match item {
                    ShowItem::Grid => self.grid = !self.grid,
                    ShowItem::Icons => self.icons = !self.icons,
                    ShowItem::Cameras => self.cameras = !self.cameras,
                    ShowItem::Lights => self.lights = !self.lights,
                    ShowItem::Stats => self.stats = !self.stats,
                }
                false
            }
            C::ToggleOnlySelected => {
                self.only_selected = !self.only_selected;
                false
            }
            C::ToggleHideAll => {
                self.hide_all = !self.hide_all;
                false
            }
            C::TogglePixelInspector => {
                self.pixel_inspector = !self.pixel_inspector;
                false
            }
            C::ToggleSnapPopover => {
                self.snap_open = !self.snap_open;
                true
            }
            C::CloseSnapPopover => {
                let was = self.snap_open;
                self.snap_open = false;
                was
            }
            C::AlignView(d) => {
                self.view_request = Some(d);
                false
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
        assert!(!s.run(ViewportCmd::ToggleShow(ShowItem::Stats)) && s.stats);
    }

    #[test]
    fn hide_all_hides_everything_of_show_and_restores_the_choices() {
        let mut s = ViewportSettings::default();
        s.pack_sections.push(PackSection {
            ext: "p".into(),
            name: "P".into(),
            layers: vec![
                ("a".into(), "A".into(), true),
                ("b".into(), "B".into(), false),
            ],
        });
        assert!(s.shows(ShowItem::Grid) && s.layer_shown("p/a") && !s.layer_shown("p/b"));
        s.run(ViewportCmd::ToggleHideAll);
        assert!(!s.shows(ShowItem::Grid) && !s.shows(ShowItem::Lights) && !s.layer_shown("p/a"));
        s.run(ViewportCmd::ToggleHideAll);
        assert!(s.shows(ShowItem::Grid) && s.layer_shown("p/a"));
        s.layers.insert("p/a".into(), false);
        assert!(!s.layer_shown("p/a"), "a switch beats the default");
        // what the project remembers, and "Hide all" is not part of it
        s.run(ViewportCmd::ToggleHideAll);
        s.run(ViewportCmd::ToggleOnlySelected);
        let f = s.to_file();
        let mut t = ViewportSettings {
            hide_all: true,
            ..Default::default()
        };
        t.apply_file(&f);
        assert!(!t.hide_all && t.only_selected && t.layers.get("p/a") == Some(&false));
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
        assert!(!s.run(ViewportCmd::ToggleShow(ShowItem::Grid)) && !s.grid);
        assert!(s.run(ViewportCmd::ToggleProjection) && s.orthographic);
        s.run(ViewportCmd::Frame(FrameWhat::All));
        assert_eq!(s.frame_request, Some(FrameWhat::All));
    }
}
