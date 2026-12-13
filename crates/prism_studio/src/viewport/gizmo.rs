//! The transform gizmos as plain maths: which handle is under the mouse, what a drag of it means,
//! how it snaps, and what it does to the local transform of an entity under a parent.
//!
//! Nothing here touches the ECS. A drag is a [`Drag`] made by [`begin`] when the mouse goes down on a
//! handle, and [`update`] turns the mouse position into a [`Delta`] (a translation in the world, a
//! turn about an axis, a scale along the gizmo's axes). [`apply`] puts a delta on an entity's start
//! transform and answers the new **local** transform, whatever the parents are. The drawing and the
//! pointer plumbing are in `viewport/mod.rs`; because this module is only numbers, the whole
//! interaction is tested by driving it with pixel positions, the way the scripted check drives the
//! real thing.
//!
//! Handles keep one size on screen ([`ARM_PX`]). Snapping rounds the *amount* of the gesture:
//! a move to the step along the axis (to the world grid itself in world space), a turn to a step in
//! degrees, a scale factor to a step.

use bevy::math::{Affine3A, Quat, Vec2, Vec3};
use bevy::transform::components::Transform;

use super::camera::View;

/// The length of an axis handle on screen, pixels.
pub const ARM_PX: f32 = 96.0;
/// How near the mouse must be to a handle to take it, pixels.
pub const PICK_PX: f32 = 9.0;
/// The fraction of a scale arm left empty around the centre cube.
pub const SCALE_GAP: f32 = 0.2;
/// Segments in a rotation ring.
const RING_SEGMENTS: usize = 72;

/// What the left mouse does on a selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tool {
    /// Pick only: no gizmo.
    Select,
    /// Move.
    #[default]
    Translate,
    /// Turn.
    Rotate,
    /// Scale.
    Scale,
}

impl Tool {
    /// Every tool, in toolbar order.
    pub const ALL: [Tool; 4] = [Tool::Select, Tool::Translate, Tool::Rotate, Tool::Scale];

    /// The label.
    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Translate => "Move",
            Tool::Rotate => "Rotate",
            Tool::Scale => "Scale",
        }
    }

    /// The key that chooses it (`Q`, `W`, `E`, `R`).
    pub fn key(self) -> &'static str {
        match self {
            Tool::Select => "Q",
            Tool::Translate => "W",
            Tool::Rotate => "E",
            Tool::Scale => "R",
        }
    }
}

/// The axes the gizmo is drawn along.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Space {
    /// The world's axes.
    #[default]
    World,
    /// The primary selection's own axes.
    Local,
}

/// A part of a gizmo the mouse can take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    /// An axis arrow (translate) or axis cube (scale): 0, 1, 2 for X, Y, Z.
    Axis(usize),
    /// A square in the plane **perpendicular to** this axis (translate).
    Plane(usize),
    /// A ring around this axis (rotate).
    Ring(usize),
    /// The centre (scale all three).
    Uniform,
}

/// The steps of snapping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    /// World units.
    pub translate: f32,
    /// Radians.
    pub rotate: f32,
    /// A scale factor.
    pub scale: f32,
}

impl Default for Snap {
    fn default() -> Self {
        Snap {
            translate: 0.5,
            rotate: 15f32.to_radians(),
            scale: 0.1,
        }
    }
}

/// Where the gizmo is: its origin, its axes, and how long an arm is in the world.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// The pivot.
    pub origin: Vec3,
    /// The axes' orientation (identity in world space).
    pub basis: Quat,
    /// Arm length, world units (`ARM_PX` pixels at the origin).
    pub len: f32,
    /// The axes are the world's: moves snap to the world grid itself.
    pub world: bool,
}

impl Frame {
    /// The frame of a gizmo at `origin` as `view` sees it.
    pub fn new(origin: Vec3, basis: Quat, world: bool, view: &View) -> Frame {
        Frame {
            origin,
            basis,
            len: view.world_per_px(origin) * ARM_PX * view.dpi,
            world,
        }
    }

    /// The direction of axis `i`.
    pub fn axis(&self, i: usize) -> Vec3 {
        self.basis * unit(i)
    }
}

fn unit(i: usize) -> Vec3 {
    [Vec3::X, Vec3::Y, Vec3::Z][i % 3]
}

/// The two axes a plane (perpendicular to axis `k`) is spanned by.
fn others(k: usize) -> (usize, usize) {
    ((k + 1) % 3, (k + 2) % 3)
}

fn dist_to_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    (a + ab * t).distance(p)
}

/// Whether `p` is inside the convex quad `q` (either winding).
fn inside_quad(p: Vec2, q: [Vec2; 4]) -> bool {
    let mut sign = 0.0f32;
    for i in 0..4 {
        let (a, b) = (q[i], q[(i + 1) % 4]);
        let c = (b - a).perp_dot(p - a);
        if c.abs() < 1e-6 {
            continue;
        }
        if sign == 0.0 {
            sign = c.signum();
        } else if c.signum() != sign {
            return false;
        }
    }
    sign != 0.0
}

/// The quad of the plane handle perpendicular to axis `k`, in the world.
pub fn plane_quad(f: &Frame, k: usize) -> [Vec3; 4] {
    let (i, j) = others(k);
    let (u, v) = (f.axis(i), f.axis(j));
    let (a, b) = (0.28 * f.len, 0.6 * f.len);
    [
        f.origin + u * a + v * a,
        f.origin + u * b + v * a,
        f.origin + u * b + v * b,
        f.origin + u * a + v * b,
    ]
}

/// The points of the ring around axis `k` (closed: the first point is repeated at the end).
pub fn ring_points(f: &Frame, k: usize) -> Vec<Vec3> {
    let (i, j) = others(k);
    let (u, v) = (f.axis(i), f.axis(j));
    let r = f.len * 0.9;
    (0..=RING_SEGMENTS)
        .map(|n| {
            let a = n as f32 / RING_SEGMENTS as f32 * std::f32::consts::TAU;
            f.origin + (u * a.cos() + v * a.sin()) * r
        })
        .collect()
}

/// Whether a ring point is on the half of the rotation sphere that faces the camera (the far half
/// cannot be grabbed, as in every editor). It uses the view axis, which is right for a perspective
/// and for an orthographic camera.
pub fn faces_camera(f: &Frame, view: &View, p: Vec3) -> bool {
    (p - f.origin).dot(-view.forward()) >= -f.len * 0.05
}

/// The handle under the mouse (the nearest), if any.
pub fn hit(tool: Tool, f: &Frame, view: &View, mouse: Vec2) -> Option<Handle> {
    let o = view.project(f.origin)?;
    let k = view.dpi;
    let mut best: Option<(f32, Handle)> = None;
    let mut offer = |key: f32, h: Handle| {
        if best.is_none_or(|(k, _)| key < k) {
            best = Some((key, h));
        }
    };
    match tool {
        Tool::Select => {}
        Tool::Translate | Tool::Scale => {
            for i in 0..3 {
                let Some(tip) = view.project(f.origin + f.axis(i) * f.len) else {
                    continue;
                };
                // An arm that points at the camera has no length on screen: not a handle.
                if (tip - o).length() < 12.0 * k {
                    continue;
                }
                // The scale arms leave a gap around the centre cube, so the centre is its own handle.
                let from = if tool == Tool::Scale {
                    o + (tip - o) * SCALE_GAP
                } else {
                    o
                };
                let d = dist_to_segment(mouse, from, tip);
                if d <= PICK_PX * k {
                    offer(d, Handle::Axis(i));
                }
            }
            if tool == Tool::Translate {
                let k_dpi = k;
                for k in 0..3 {
                    let q = plane_quad(f, k).map(|p| view.project(p));
                    if let [Some(a), Some(b), Some(c), Some(d)] = q
                        && inside_quad(mouse, [a, b, c, d])
                    {
                        offer(PICK_PX * 0.7 * k_dpi, Handle::Plane(k));
                    }
                }
            } else if mouse.distance(o) <= 13.0 * k {
                offer(mouse.distance(o) * 0.4, Handle::Uniform);
            }
        }
        Tool::Rotate => {
            let dpi = k;
            for k in 0..3 {
                let pts = ring_points(f, k);
                let px: Vec<Option<Vec2>> = pts.iter().map(|p| view.project(*p)).collect();
                for n in 0..pts.len() - 1 {
                    let (Some(a), Some(b)) = (px[n], px[n + 1]) else {
                        continue;
                    };
                    if !faces_camera(f, view, pts[n]) {
                        continue;
                    }
                    let d = dist_to_segment(mouse, a, b);
                    if d <= PICK_PX * dpi {
                        offer(d, Handle::Ring(k));
                    }
                }
            }
        }
    }
    best.map(|(_, h)| h)
}

/// What the mouse took, kept for the whole drag.
#[derive(Clone, Debug)]
pub struct Drag {
    /// The tool.
    pub tool: Tool,
    /// The handle.
    pub handle: Handle,
    /// The gizmo's frame when the drag started (the frame does not follow a drag).
    pub frame: Frame,
    grab: Grab,
}

#[derive(Clone, Copy, Debug)]
enum Grab {
    /// The parameter along the axis line under the mouse at the start.
    Axis { t0: f32 },
    /// The point on the plane under the mouse at the start.
    Plane { p0: Vec3 },
    /// A turn: the mouse at the start, the ring's tangent on screen there and the ring's radius in
    /// pixels (angle = pixels along the tangent over the radius).
    Ring {
        mouse0: Vec2,
        tangent_px: Vec2,
        radius_px: f32,
    },
    /// Uniform scale: the mouse at the start.
    Uniform { mouse0: Vec2 },
}

/// The point of the axis line `origin + dir * t` nearest to the ray, as `t`.
fn axis_param(ray: (Vec3, Vec3), origin: Vec3, dir: Vec3) -> Option<f32> {
    let (ro, rd) = ray;
    let r = ro - origin;
    let (a, b, c) = (rd.dot(rd), rd.dot(dir), dir.dot(dir));
    let (d, e) = (rd.dot(r), dir.dot(r));
    let denom = a * c - b * b;
    // A ray parallel to the axis says nothing about where along it the mouse is.
    (denom.abs() > 1e-6).then(|| (a * e - b * d) / denom)
}

/// Where the ray meets the plane through `origin` with `normal`.
pub(super) fn ray_plane(ray: (Vec3, Vec3), origin: Vec3, normal: Vec3) -> Option<Vec3> {
    let (ro, rd) = ray;
    let denom = rd.dot(normal);
    if denom.abs() < 1e-5 {
        return None;
    }
    let t = (origin - ro).dot(normal) / denom;
    (t > 0.0).then(|| ro + rd * t)
}

/// Starts a drag of `handle` with the mouse at `mouse`.
pub fn begin(tool: Tool, handle: Handle, frame: Frame, view: &View, mouse: Vec2) -> Option<Drag> {
    let ray = view.ray(mouse);
    let grab = match (tool, handle) {
        (Tool::Translate | Tool::Scale, Handle::Axis(i)) => Grab::Axis {
            t0: axis_param(ray, frame.origin, frame.axis(i))?,
        },
        (Tool::Translate, Handle::Plane(k)) => Grab::Plane {
            p0: ray_plane(ray, frame.origin, frame.axis(k))?,
        },
        (Tool::Scale, Handle::Uniform) => Grab::Uniform { mouse0: mouse },
        (Tool::Rotate, Handle::Ring(k)) => {
            // The ring point nearest the mouse, and which way the ring runs there.
            let pts = ring_points(&frame, k);
            let (mut best, mut at) = (f32::MAX, 0);
            for (n, p) in pts.iter().enumerate() {
                if let Some(px) = view.project(*p) {
                    let d = px.distance(mouse);
                    if d < best && faces_camera(&frame, view, *p) {
                        (best, at) = (d, n);
                    }
                }
            }
            let p = pts[at];
            let tangent = frame.axis(k).cross(p - frame.origin).normalize_or_zero();
            let eps = frame.len * 0.02;
            let a = view.project(p)?;
            let b = view.project(p + tangent * eps)?;
            let c = view.project(frame.origin)?;
            Grab::Ring {
                mouse0: mouse,
                tangent_px: (b - a).normalize_or_zero(),
                radius_px: a.distance(c).max(8.0),
            }
        }
        _ => return None,
    };
    Some(Drag {
        tool,
        handle,
        frame,
        grab,
    })
}

fn round_to(x: f32, step: f32) -> f32 {
    if step <= 1e-6 {
        x
    } else {
        (x / step).round() * step
    }
}

/// What a drag has done so far.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Delta {
    /// Move by this, in the world.
    Translate(Vec3),
    /// Turn by `angle` radians about `axis` (a world direction) through the pivot.
    Rotate {
        /// The world axis.
        axis: Vec3,
        /// Radians.
        angle: f32,
    },
    /// Scale by these factors along the gizmo's axes, about the pivot.
    Scale(Vec3),
}

/// The delta of the drag with the mouse at `mouse`; `snap` is `Some` while snapping is on.
/// `None` when the mouse is somewhere the gesture means nothing (a ray parallel to the plane).
pub fn update(d: &Drag, view: &View, mouse: Vec2, snap: Option<&Snap>) -> Option<Delta> {
    let f = &d.frame;
    let ray = view.ray(mouse);
    match (d.tool, d.handle, d.grab) {
        (Tool::Translate, Handle::Axis(i), Grab::Axis { t0 }) => {
            let mut t = axis_param(ray, f.origin, f.axis(i))? - t0;
            if let Some(s) = snap {
                t = if f.world {
                    round_to(f.origin[i] + t, s.translate) - f.origin[i]
                } else {
                    round_to(t, s.translate)
                };
            }
            Some(Delta::Translate(f.axis(i) * t))
        }
        (Tool::Translate, Handle::Plane(k), Grab::Plane { p0 }) => {
            let p = ray_plane(ray, f.origin, f.axis(k))?;
            let mut delta = p - p0;
            if let Some(s) = snap {
                let (i, j) = others(k);
                if f.world {
                    for c in [i, j] {
                        delta[c] = round_to(f.origin[c] + delta[c], s.translate) - f.origin[c];
                    }
                } else {
                    let (u, v) = (f.axis(i), f.axis(j));
                    delta = u * round_to(delta.dot(u), s.translate)
                        + v * round_to(delta.dot(v), s.translate);
                }
            }
            Some(Delta::Translate(delta))
        }
        (
            Tool::Rotate,
            Handle::Ring(k),
            Grab::Ring {
                mouse0,
                tangent_px,
                radius_px,
            },
        ) => {
            let mut angle = (mouse - mouse0).dot(tangent_px) / radius_px;
            if let Some(s) = snap {
                angle = round_to(angle, s.rotate);
            }
            Some(Delta::Rotate {
                axis: f.axis(k),
                angle,
            })
        }
        (Tool::Scale, Handle::Axis(i), Grab::Axis { t0 }) => {
            let t = axis_param(ray, f.origin, f.axis(i))?;
            let mut factor = (t / t0.max(f.len * 0.25)).clamp(0.01, 100.0);
            if let Some(s) = snap {
                factor = (1.0 + round_to(factor - 1.0, s.scale)).max(0.01);
            }
            let mut v = Vec3::ONE;
            v[i] = factor;
            Some(Delta::Scale(v))
        }
        (Tool::Scale, Handle::Uniform, Grab::Uniform { mouse0 }) => {
            let m = mouse - mouse0;
            let mut factor = ((m.x - m.y) / 200.0).exp().clamp(0.01, 100.0);
            if let Some(s) = snap {
                factor = (1.0 + round_to(factor - 1.0, s.scale)).max(0.01);
            }
            Some(Delta::Scale(Vec3::splat(factor)))
        }
        _ => None,
    }
}

/// An entity as the gizmo sees it: its local transform and its parent's world matrix.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    /// The local transform when the drag began.
    pub local: Transform,
    /// The parent's world matrix (identity for a root).
    pub parent: Affine3A,
}

/// What a delta changes of an entity's local transform. A field the gesture does not touch stays
/// `None`, so the file only gets the lines that moved.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Change {
    /// The new local translation.
    pub translation: Option<Vec3>,
    /// The new local rotation.
    pub rotation: Option<Quat>,
    /// The new local scale.
    pub scale: Option<Vec3>,
}

impl Change {
    /// The transform with the change on it.
    pub fn on(&self, t: Transform) -> Transform {
        Transform {
            translation: self.translation.unwrap_or(t.translation),
            rotation: self.rotation.unwrap_or(t.rotation),
            scale: self.scale.unwrap_or(t.scale),
        }
    }

    /// Whether nothing changes.
    pub fn is_none(&self) -> bool {
        self.translation.is_none() && self.rotation.is_none() && self.scale.is_none()
    }
}

/// Puts `delta` on the entity as it was at the start of the drag. `pivot` and `basis` are the
/// gizmo's (a selection turns and scales about one point).
pub fn apply(t: &Target, delta: &Delta, pivot: Vec3, basis: Quat) -> Change {
    let world = t.parent * t.local.compute_affine();
    let (_, wr, wt) = world.to_scale_rotation_translation();
    let (_, parent_rot, _) = t.parent.to_scale_rotation_translation();
    let to_local = |p: Vec3| t.parent.inverse().transform_point3(p);
    let moved = |p: Vec3| {
        let l = to_local(p);
        (l.distance(t.local.translation) > 1e-6).then_some(l)
    };
    match *delta {
        Delta::Translate(d) => Change {
            translation: moved(wt + d),
            ..Change::default()
        },
        Delta::Rotate { axis, angle } => {
            let q = Quat::from_axis_angle(axis.normalize_or_zero(), angle);
            let new_rot = (parent_rot.inverse() * q * wr).normalize();
            Change {
                translation: moved(pivot + q * (wt - pivot)),
                rotation: (angle != 0.0).then_some(new_rot),
                scale: None,
            }
        }
        Delta::Scale(f) => {
            let rel = basis.inverse() * (wt - pivot);
            Change {
                translation: moved(pivot + basis * (rel * f)),
                rotation: None,
                scale: (f != Vec3::ONE).then_some(t.local.scale * f),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::camera::EditorCamera;
    use super::*;

    const SIZE: Vec2 = Vec2::new(900.0, 600.0);

    fn cam() -> EditorCamera {
        EditorCamera {
            focus: Vec3::ZERO,
            yaw: 0.5,
            pitch: -0.4,
            distance: 8.0,
            ..EditorCamera::default()
        }
    }

    fn setup() -> (View, Frame) {
        let v = cam().view(SIZE);
        let f = Frame::new(Vec3::ZERO, Quat::IDENTITY, true, &v);
        (v, f)
    }

    fn px(v: &View, p: Vec3) -> Vec2 {
        v.project(p).unwrap()
    }

    #[test]
    fn handles_are_the_same_size_on_screen_wherever_they_are() {
        let c = cam();
        let v = c.view(SIZE);
        for at in [Vec3::ZERO, c.focus + c.forward() * 40.0] {
            let f = Frame::new(at, Quat::IDENTITY, true, &v);
            let tip = px(&v, at + f.axis(0) * f.len);
            let o = px(&v, at);
            // The arm is ARM_PX long along the axis' screen projection, at most.
            assert!((tip - o).length() <= ARM_PX + 1.0);
        }
    }

    #[test]
    fn the_mouse_takes_the_arrow_it_is_on_and_nothing_far_from_it() {
        let (v, f) = setup();
        for i in 0..3 {
            let mid = px(&v, f.origin + f.axis(i) * f.len * 0.7);
            assert_eq!(hit(Tool::Translate, &f, &v, mid), Some(Handle::Axis(i)));
        }
        assert_eq!(hit(Tool::Translate, &f, &v, Vec2::new(5.0, 5.0)), None);
        assert_eq!(
            hit(Tool::Select, &f, &v, px(&v, f.axis(0) * 0.7 * f.len)),
            None
        );
    }

    #[test]
    fn a_plane_square_is_taken_inside_and_an_axis_wins_on_its_line() {
        let (v, f) = setup();
        let q = plane_quad(&f, 1);
        let centre = (q[0] + q[2]) * 0.5;
        assert_eq!(
            hit(Tool::Translate, &f, &v, px(&v, centre)),
            Some(Handle::Plane(1))
        );
        let on_x = px(&v, f.axis(0) * f.len * 0.9);
        assert_eq!(hit(Tool::Translate, &f, &v, on_x), Some(Handle::Axis(0)));
    }

    #[test]
    fn an_arrow_that_points_at_the_camera_is_not_a_handle() {
        // Looking straight down -Z: the Z arm has no length on screen.
        let c = EditorCamera {
            yaw: 0.0,
            pitch: 0.0,
            ..cam()
        };
        let v = c.view(SIZE);
        let f = Frame::new(Vec3::ZERO, Quat::IDENTITY, true, &v);
        let o = px(&v, Vec3::ZERO);
        assert_ne!(
            hit(Tool::Translate, &f, &v, o + Vec2::new(3.0, 0.0)),
            Some(Handle::Axis(2))
        );
    }

    #[test]
    fn dragging_an_arrow_moves_along_the_axis_only() {
        let (v, f) = setup();
        let start = px(&v, f.axis(0) * f.len * 0.7);
        let d = begin(Tool::Translate, Handle::Axis(0), f, &v, start).unwrap();
        let target = px(&v, f.axis(0) * (f.len * 0.7 + 1.5));
        let Some(Delta::Translate(t)) = update(&d, &v, target, None) else {
            panic!("a translation");
        };
        assert!((t - Vec3::X * 1.5).length() < 0.02, "{t:?}");
        // Pointing at nothing in particular still keeps it on the axis.
        let Some(Delta::Translate(t)) = update(&d, &v, target + Vec2::new(0.0, 80.0), None) else {
            panic!("a translation");
        };
        assert!(t.y.abs() < 1e-4 && t.z.abs() < 1e-4);
    }

    #[test]
    fn snapping_a_move_goes_to_the_world_grid_or_the_local_step() {
        let (v, mut f) = setup();
        f.origin = Vec3::new(0.2, 0.0, 0.0);
        let start = px(&v, f.origin + f.axis(0) * f.len * 0.7);
        let d = begin(Tool::Translate, Handle::Axis(0), f, &v, start).unwrap();
        let target = px(&v, f.origin + f.axis(0) * (f.len * 0.7 + 1.3));
        let snap = Snap::default();
        let Some(Delta::Translate(t)) = update(&d, &v, target, Some(&snap)) else {
            panic!()
        };
        // World space: the result lands on the grid (0.2 + 1.3 = 1.5 is a multiple of 0.5).
        let on_grid = (f.origin.x + t.x) / 0.5;
        assert!((on_grid - on_grid.round()).abs() < 1e-3, "{t:?}");
        // Local space: the amount is a multiple of the step (1.3 rounds to 1.5).
        f.world = false;
        let d = begin(Tool::Translate, Handle::Axis(0), f, &v, start).unwrap();
        let Some(Delta::Translate(t)) = update(&d, &v, target, Some(&snap)) else {
            panic!()
        };
        assert!((t.x - 1.5).abs() < 1e-3, "{t:?}");
    }

    #[test]
    fn a_plane_drag_moves_in_the_plane() {
        let (v, f) = setup();
        let q = plane_quad(&f, 1);
        let centre = (q[0] + q[2]) * 0.5;
        let d = begin(Tool::Translate, Handle::Plane(1), f, &v, px(&v, centre)).unwrap();
        let to = centre + Vec3::new(1.0, 0.0, -2.0);
        let Some(Delta::Translate(t)) = update(&d, &v, px(&v, to), None) else {
            panic!()
        };
        assert!((t - Vec3::new(1.0, 0.0, -2.0)).length() < 0.02, "{t:?}");
    }

    #[test]
    fn rotating_a_ring_turns_about_its_axis_and_snaps_to_steps() {
        let (v, f) = setup();
        // Grab the Y ring on the camera's side, and move along its tangent.
        let ring = ring_points(&f, 1);
        let p = ring
            .iter()
            .copied()
            .filter(|p| faces_camera(&f, &v, *p))
            .max_by(|a, b| {
                let ca = (a.x - f.origin.x).abs() + (a.z - f.origin.z).abs();
                let cb = (b.x - f.origin.x).abs() + (b.z - f.origin.z).abs();
                ca.total_cmp(&cb)
            })
            .unwrap();
        let start = px(&v, p);
        assert_eq!(hit(Tool::Rotate, &f, &v, start), Some(Handle::Ring(1)));
        let d = begin(Tool::Rotate, Handle::Ring(1), f, &v, start).unwrap();
        let tangent = f.axis(1).cross(p - f.origin).normalize();
        let step = f.len * 0.9 * 0.4;
        let moved = px(&v, p + tangent * step * 0.5);
        let Some(Delta::Rotate { axis, angle }) = update(&d, &v, moved, None) else {
            panic!()
        };
        assert_eq!(axis, Vec3::Y);
        assert!(angle.abs() > 0.05 && angle.abs() < 1.5, "{angle}");
        let snap = Snap::default();
        let Some(Delta::Rotate { angle: a2, .. }) = update(&d, &v, moved, Some(&snap)) else {
            panic!()
        };
        assert!(
            ((a2 / snap.rotate).round() * snap.rotate - a2).abs() < 1e-4,
            "{a2}"
        );
        // The other direction turns the other way.
        let back = px(&v, p - tangent * step * 0.5);
        let Some(Delta::Rotate { angle: a3, .. }) = update(&d, &v, back, None) else {
            panic!()
        };
        assert!(a3 * angle < 0.0);
    }

    #[test]
    fn scaling_pulls_a_factor_and_snaps_it() {
        let (v, f) = setup();
        let start = px(&v, f.axis(2) * f.len);
        let d = begin(Tool::Scale, Handle::Axis(2), f, &v, start).unwrap();
        let out = px(&v, f.axis(2) * f.len * 2.0);
        let Some(Delta::Scale(s)) = update(&d, &v, out, None) else {
            panic!()
        };
        assert!(
            (s.z - 2.0).abs() < 0.05 && s.x == 1.0 && s.y == 1.0,
            "{s:?}"
        );
        let near = px(&v, f.axis(2) * f.len * 1.23);
        let Some(Delta::Scale(s)) = update(&d, &v, near, Some(&Snap::default())) else {
            panic!()
        };
        let steps = (s.z - 1.0) / 0.1;
        assert!((steps - steps.round()).abs() < 1e-3, "{s:?}");
        // The centre scales all three.
        let o = px(&v, f.origin);
        assert_eq!(hit(Tool::Scale, &f, &v, o), Some(Handle::Uniform));
        let d = begin(Tool::Scale, Handle::Uniform, f, &v, o).unwrap();
        let Some(Delta::Scale(s)) = update(&d, &v, o + Vec2::new(100.0, 0.0), None) else {
            panic!()
        };
        assert!(s.x > 1.0 && s.x == s.y && s.y == s.z);
    }

    fn target(local: Transform, parent: Transform) -> Target {
        Target {
            local,
            parent: parent.compute_affine(),
        }
    }

    #[test]
    fn a_world_move_of_a_child_of_a_turned_and_scaled_parent_lands_where_it_should() {
        let parent = Transform {
            translation: Vec3::new(10.0, 0.0, 0.0),
            rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            scale: Vec3::splat(2.0),
        };
        let local = Transform::from_xyz(1.0, 0.0, 0.0);
        let t = target(local, parent);
        let world_before: Vec3 = (t.parent * local.compute_affine()).translation.into();
        let ch = apply(
            &t,
            &Delta::Translate(Vec3::new(0.0, 0.0, 3.0)),
            Vec3::ZERO,
            Quat::IDENTITY,
        );
        let after = ch.on(local);
        let world_after: Vec3 = (t.parent * after.compute_affine()).translation.into();
        let moved = world_after - world_before;
        assert!(
            (moved - Vec3::new(0.0, 0.0, 3.0)).length() < 1e-4,
            "{moved:?}"
        );
        assert!(ch.rotation.is_none() && ch.scale.is_none());
    }

    #[test]
    fn rotating_a_selection_turns_each_about_the_pivot() {
        let a = target(Transform::from_xyz(2.0, 0.0, 0.0), Transform::IDENTITY);
        let delta = Delta::Rotate {
            axis: Vec3::Y,
            angle: std::f32::consts::PI,
        };
        let ch = apply(&a, &delta, Vec3::ZERO, Quat::IDENTITY);
        let t = ch.on(a.local);
        assert!((t.translation - Vec3::new(-2.0, 0.0, 0.0)).length() < 1e-4);
        assert!((t.rotation * Vec3::X + Vec3::X).length() < 1e-4);
        // Its own pivot: only the rotation changes, the translation line is left alone.
        let ch = apply(&a, &delta, a.local.translation, Quat::IDENTITY);
        assert!(ch.translation.is_none() && ch.rotation.is_some());
    }

    #[test]
    fn scaling_a_selection_moves_the_others_away_from_the_pivot() {
        let a = target(Transform::from_xyz(2.0, 0.0, 0.0), Transform::IDENTITY);
        let ch = apply(
            &a,
            &Delta::Scale(Vec3::new(2.0, 1.0, 1.0)),
            Vec3::ZERO,
            Quat::IDENTITY,
        );
        let t = ch.on(a.local);
        assert!((t.translation.x - 4.0).abs() < 1e-5);
        assert!((t.scale - Vec3::new(2.0, 1.0, 1.0)).length() < 1e-6);
        assert!(ch.rotation.is_none());
    }

    #[test]
    fn a_zero_gesture_changes_nothing() {
        let a = target(Transform::from_xyz(1.0, 2.0, 3.0), Transform::IDENTITY);
        let own = a.local.translation;
        assert!(
            apply(
                &a,
                &Delta::Translate(Vec3::ZERO),
                Vec3::ZERO,
                Quat::IDENTITY
            )
            .is_none()
        );
        let turn = Delta::Rotate {
            axis: Vec3::Y,
            angle: 0.0,
        };
        assert!(apply(&a, &turn, own, Quat::IDENTITY).is_none());
        assert!(apply(&a, &Delta::Scale(Vec3::ONE), own, Quat::IDENTITY).is_none());
    }
}
