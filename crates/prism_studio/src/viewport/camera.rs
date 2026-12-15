//! The editor camera: orbit, pan, look, fly, zoom and frame, as plain maths over a small state
//! (no ECS, so every rule is a unit test), and [`View`], the projection the gizmos and the picking
//! share with the camera that draws.
//!
//! The state is a focus point, two angles and a distance: the eye sits `distance` behind the focus
//! along the view direction. **Orbit** turns the angles around the focus; **look** (right mouse)
//! turns them around the *eye* (the focus follows); **pan** moves the focus across the view plane;
//! **fly** moves it along the view axes; **zoom** changes the distance (toward the cursor's ray, so
//! the point under the cursor stays under it).

use bevy::math::{Mat4, Quat, Vec2, Vec3, Vec4};
use bevy::transform::components::Transform;

/// The steepest the view looks up or down, radians (a pole would flip the up vector).
const MAX_PITCH: f32 = 1.553_343; // 89 degrees
/// The closest and the farthest the eye can be from the focus.
const MIN_DISTANCE: f32 = 0.02;
const MAX_DISTANCE: f32 = 20_000.0;
/// Radians turned per pixel of an orbit or a look drag.
const TURN_PER_PX: f32 = 0.005;

/// Where the editor camera is and how it sees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditorCamera {
    /// The point the camera orbits and zooms toward.
    pub focus: Vec3,
    /// Turn about the world's up axis, radians.
    pub yaw: f32,
    /// Look up (positive) or down, radians.
    pub pitch: f32,
    /// Eye to focus, in world units. In an orthographic view it sets the scale.
    pub distance: f32,
    /// The vertical field of view, radians (an orthographic view shows the same height at the
    /// focus).
    pub fov_y: f32,
    /// Orthographic rather than perspective.
    pub orthographic: bool,
    /// Fly speed, world units per second (`Shift` triples it).
    pub fly_speed: f32,
}

impl Default for EditorCamera {
    fn default() -> Self {
        Self {
            focus: Vec3::new(0.0, 0.5, 0.0),
            yaw: 0.45,
            pitch: -0.45,
            distance: 9.0,
            fov_y: 50f32.to_radians(),
            orthographic: false,
            fly_speed: 6.0,
        }
    }
}

impl EditorCamera {
    /// The camera's orientation.
    pub fn rotation(&self) -> Quat {
        Quat::from_euler(bevy::math::EulerRot::YXZ, self.yaw, self.pitch, 0.0)
    }

    /// The direction the camera looks.
    pub fn forward(&self) -> Vec3 {
        self.rotation() * Vec3::NEG_Z
    }

    /// Where the eye is.
    pub fn eye(&self) -> Vec3 {
        self.focus - self.forward() * self.distance
    }

    /// The camera's transform.
    pub fn transform(&self) -> Transform {
        Transform {
            translation: self.eye(),
            rotation: self.rotation(),
            scale: Vec3::ONE,
        }
    }

    /// World units per screen pixel at the focus, for a view `height` pixels tall.
    pub fn world_per_px(&self, height: f32) -> f32 {
        2.0 * (self.fov_y * 0.5).tan() * self.distance / height.max(1.0)
    }

    /// Looks at the focus from a side of the axis gizmo (`+X` is the view from the right).
    pub fn look_from(&mut self, side: super::model::ViewDir) {
        let f = -side.axis();
        self.pitch = f.y.asin().clamp(-MAX_PITCH, MAX_PITCH);
        // straight above or below keeps the turn it had
        if f.x.abs() + f.z.abs() > 1e-4 {
            self.yaw = (-f.x).atan2(-f.z);
        }
    }

    /// Alt + left drag: turns around the focus.
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * TURN_PER_PX;
        self.pitch = (self.pitch - dy * TURN_PER_PX).clamp(-MAX_PITCH, MAX_PITCH);
    }

    /// Right drag: turns around the eye, the focus follows.
    pub fn look(&mut self, dx: f32, dy: f32) {
        let eye = self.eye();
        self.yaw -= dx * TURN_PER_PX;
        self.pitch = (self.pitch - dy * TURN_PER_PX).clamp(-MAX_PITCH, MAX_PITCH);
        self.focus = eye + self.forward() * self.distance;
    }

    /// Middle drag: the scene follows the pointer.
    pub fn pan(&mut self, dx: f32, dy: f32, height: f32) {
        let k = self.world_per_px(height);
        let r = self.rotation();
        self.focus += (-(r * Vec3::X) * dx + (r * Vec3::Y) * dy) * k;
    }

    /// Moves along the view axes (`x` right, `y` up, `z` back), `dt` seconds at the fly speed.
    pub fn fly(&mut self, local: Vec3, dt: f32, fast: bool) {
        if local == Vec3::ZERO {
            return;
        }
        let k = self.fly_speed * dt * if fast { 3.0 } else { 1.0 };
        self.focus += self.rotation() * local.normalize() * k;
    }

    /// Scroll: closer (`amount > 0`) or farther, by 10% a notch. In a perspective view the eye
    /// moves along `ray` (the direction from the eye through the cursor) so the point under the
    /// cursor stays put; the focus keeps its distance in front of the eye.
    pub fn zoom(&mut self, amount: f32, ray: Option<Vec3>) {
        let d = (self.distance * 0.9f32.powf(amount)).clamp(MIN_DISTANCE, MAX_DISTANCE);
        if let (Some(ray), false) = (ray, self.orthographic) {
            let eye = self.eye() + ray.normalize_or_zero() * (self.distance - d);
            self.distance = d;
            self.focus = eye + self.forward() * d;
        } else {
            self.distance = d;
        }
    }

    /// Frames a sphere: looks at `center` from the current direction, far enough that it fits in a
    /// view of this `aspect` (width over height).
    pub fn frame(&mut self, center: Vec3, radius: f32, aspect: f32) {
        let half_y = self.fov_y * 0.5;
        let half_x = (half_y.tan() * aspect.max(0.1)).atan();
        let fit = radius.max(0.05) / half_y.min(half_x).sin();
        self.focus = center;
        self.distance = (fit * 1.15).clamp(MIN_DISTANCE, MAX_DISTANCE);
    }

    /// The projection a view of `size` pixels has with this camera.
    pub fn view(&self, size: Vec2) -> View {
        View::new(self, size)
    }
}

/// What a camera sees, as matrices: projects world points to pixels and pixels to rays. The same
/// maths the camera draws with, so a gizmo handle is drawn where the mouse finds it.
#[derive(Clone, Copy, Debug)]
pub struct View {
    clip_from_world: Mat4,
    world_from_clip: Mat4,
    /// The eye.
    pub eye: Vec3,
    /// The view size in pixels.
    pub size: Vec2,
    /// World units per pixel at distance 1 along the view axis (perspective) or everywhere
    /// (orthographic).
    per_px_at_1: f32,
    orthographic: bool,
    forward: Vec3,
    /// Image pixels per logical pixel: sizes given in logical pixels (a handle's length) are
    /// multiplied by it.
    pub dpi: f32,
}

impl View {
    /// The same view with a pixel density.
    pub fn with_dpi(mut self, dpi: f32) -> View {
        self.dpi = dpi.max(1.0);
        self
    }

    #[allow(deprecated)]
    fn new(cam: &EditorCamera, size: Vec2) -> View {
        let size = size.max(Vec2::ONE);
        let aspect = size.x / size.y;
        let t = cam.transform();
        let view_from_world = t.to_matrix().inverse();
        let half_h = (cam.fov_y * 0.5).tan();
        let (clip_from_view, per_px_at_1) = if cam.orthographic {
            let h = 2.0 * half_h * cam.distance;
            (
                Mat4::orthographic_rh(
                    -h * aspect * 0.5,
                    h * aspect * 0.5,
                    -h * 0.5,
                    h * 0.5,
                    -MAX_DISTANCE,
                    MAX_DISTANCE,
                ),
                h / size.y,
            )
        } else {
            (
                Mat4::perspective_rh(cam.fov_y, aspect, 0.05, 100_000.0),
                2.0 * half_h / size.y,
            )
        };
        let clip_from_world = clip_from_view * view_from_world;
        View {
            clip_from_world,
            world_from_clip: clip_from_world.inverse(),
            eye: t.translation,
            size,
            per_px_at_1,
            orthographic: cam.orthographic,
            forward: cam.forward(),
            dpi: 1.0,
        }
    }

    /// The pixel (origin top left) a world point lands on; `None` if it is behind the eye.
    pub fn project(&self, world: Vec3) -> Option<Vec2> {
        let c = self.clip_from_world * Vec4::new(world.x, world.y, world.z, 1.0);
        if c.w <= 1e-6 {
            return None;
        }
        let ndc = c.truncate() / c.w;
        if !ndc.is_finite() {
            return None;
        }
        Some(Vec2::new(
            (ndc.x * 0.5 + 0.5) * self.size.x,
            (0.5 - ndc.y * 0.5) * self.size.y,
        ))
    }

    /// The ray under a pixel: its origin and unit direction.
    pub fn ray(&self, px: Vec2) -> (Vec3, Vec3) {
        let ndc = Vec2::new(
            px.x / self.size.x * 2.0 - 1.0,
            1.0 - px.y / self.size.y * 2.0,
        );
        let un = |z: f32| {
            let p = self.world_from_clip * Vec4::new(ndc.x, ndc.y, z, 1.0);
            p.truncate() / p.w
        };
        let (near, far) = (un(0.0), un(1.0));
        (near, (far - near).normalize_or_zero())
    }

    /// World units one pixel covers at `world` (so a handle can keep one size on screen).
    pub fn world_per_px(&self, world: Vec3) -> f32 {
        if self.orthographic {
            self.per_px_at_1
        } else {
            self.per_px_at_1 * (world - self.eye).dot(self.forward).max(0.01)
        }
    }

    /// The direction the camera looks.
    pub fn forward(&self) -> Vec3 {
        self.forward
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-3
    }

    fn default_cam() -> EditorCamera {
        EditorCamera {
            focus: Vec3::ZERO,
            distance: 10.0,
            ..EditorCamera::default()
        }
    }

    #[test]
    fn the_eye_is_behind_the_focus_and_orbit_keeps_the_focus() {
        let mut c = EditorCamera::default();
        let focus = c.focus;
        assert!(((c.eye() - focus).length() - c.distance).abs() < 1e-4);
        c.orbit(120.0, -40.0);
        assert!(close(c.focus, focus));
        assert!(((c.eye() - c.focus).length() - c.distance).abs() < 1e-4);
        // Never over the pole.
        c.orbit(0.0, 100_000.0);
        assert!(c.pitch >= -MAX_PITCH && c.pitch <= MAX_PITCH);
        assert!(c.rotation().is_finite());
    }

    #[test]
    fn look_keeps_the_eye_and_moves_the_focus() {
        let mut c = EditorCamera::default();
        let eye = c.eye();
        c.look(80.0, 30.0);
        assert!(close(c.eye(), eye), "{:?} {:?}", c.eye(), eye);
        assert!(!close(c.focus, EditorCamera::default().focus));
    }

    #[test]
    fn pan_moves_the_scene_with_the_pointer() {
        let mut c = EditorCamera {
            yaw: 0.0,
            pitch: 0.0,
            ..default_cam()
        };
        let size = Vec2::new(800.0, 600.0);
        let p = c.view(size).project(Vec3::ZERO).unwrap();
        // Drag 100 px right: the origin moves 100 px right on screen.
        c.pan(100.0, 0.0, 600.0);
        let q = c.view(size).project(Vec3::ZERO).unwrap();
        assert!(
            (q.x - p.x - 100.0).abs() < 0.5 && (q.y - p.y).abs() < 0.5,
            "{p} {q}"
        );
    }

    #[test]
    fn fly_goes_where_the_camera_looks() {
        let mut c = default_cam();
        let f = c.forward();
        let eye = c.eye();
        c.fly(Vec3::NEG_Z, 0.5, false);
        assert!(close(c.eye(), eye + f * c.fly_speed * 0.5));
        let eye = c.eye();
        c.fly(Vec3::NEG_Z, 0.5, true);
        assert!(close(c.eye(), eye + f * c.fly_speed * 1.5));
    }

    #[test]
    fn zooming_toward_the_cursor_keeps_the_point_under_it() {
        let size = Vec2::new(900.0, 600.0);
        let mut c = default_cam();
        let v = c.view(size);
        let (o, d) = v.ray(Vec2::new(700.0, 150.0));
        // A point on that ray, 7 units out.
        let target = o + d * 7.0;
        let before = v.project(target).unwrap();
        c.zoom(3.0, Some(d));
        let after = c.view(size).project(target).unwrap();
        assert!((before - after).length() < 0.5, "{before} {after}");
        assert!(c.distance < 10.0);
        // Orthographic zoom only changes the scale.
        let mut o = EditorCamera {
            orthographic: true,
            ..default_cam()
        };
        let focus = o.focus;
        o.zoom(2.0, Some(d));
        assert!(o.distance < 10.0 && close(o.focus, focus));
    }

    #[test]
    fn zoom_is_clamped() {
        let mut c = default_cam();
        c.zoom(10_000.0, None);
        assert!(c.distance >= MIN_DISTANCE);
        c.zoom(-100_000.0, None);
        assert!(c.distance <= MAX_DISTANCE);
    }

    #[test]
    fn frame_fits_the_sphere_in_a_wide_and_a_tall_view() {
        for aspect in [2.0, 0.5] {
            let mut c = default_cam();
            let center = Vec3::new(5.0, 1.0, -3.0);
            c.frame(center, 2.0, aspect);
            assert!(close(c.focus, center));
            let size = Vec2::new(600.0 * aspect, 600.0);
            let v = c.view(size);
            let r = c.rotation();
            for off in [r * Vec3::X, -(r * Vec3::X), r * Vec3::Y, -(r * Vec3::Y)] {
                let p = v.project(center + off * 2.0).unwrap();
                assert!(
                    p.x > 0.0 && p.x < size.x && p.y > 0.0 && p.y < size.y,
                    "aspect {aspect}: {p} outside {size}"
                );
            }
        }
    }

    #[test]
    fn project_and_ray_agree_and_handle_behind_the_eye() {
        let c = default_cam();
        let size = Vec2::new(640.0, 480.0);
        let v = c.view(size);
        let p = Vec3::new(1.0, 2.0, -1.0);
        let px = v.project(p).unwrap();
        let (o, d) = v.ray(px);
        let to = p - o;
        assert!((to - d * to.dot(d)).length() < 1e-2, "{to:?}");
        let centre = v.project(c.focus).unwrap();
        assert!((centre - size * 0.5).length() < 0.5);
        assert!(v.project(c.eye() - c.forward() * 3.0).is_none());
    }

    #[test]
    fn handles_keep_their_size_on_screen() {
        let c = default_cam();
        let v = c.view(Vec2::new(800.0, 600.0));
        for p in [Vec3::ZERO, c.focus + c.forward() * 30.0] {
            let k = v.world_per_px(p);
            let right = c.rotation() * Vec3::X;
            let a = v.project(p).unwrap();
            let b = v.project(p + right * k * 80.0).unwrap();
            assert!(
                ((b - a).length() - 80.0).abs() < 1.0,
                "{}",
                (b - a).length()
            );
        }
        let o = EditorCamera {
            orthographic: true,
            ..default_cam()
        };
        let v = o.view(Vec2::new(800.0, 600.0));
        let k = v.world_per_px(Vec3::ZERO);
        let right = o.rotation() * Vec3::X;
        let a = v.project(Vec3::ZERO).unwrap();
        let b = v.project(right * k * 80.0).unwrap();
        assert!(((b - a).length() - 80.0).abs() < 1.0);
    }

    #[test]
    fn an_axis_click_looks_at_the_scene_from_that_side() {
        use super::super::model::ViewDir;
        for d in ViewDir::ALL {
            let mut c = default_cam();
            c.look_from(d);
            let eye_side = (c.eye() - c.focus).normalize();
            let want = d.axis();
            // straight above or below stops a hair short of the pole (the pitch is clamped)
            assert!(
                eye_side.dot(want) > 0.999,
                "{}: the eye is at {eye_side:?}, want {want:?}",
                d.label()
            );
        }
    }
}
