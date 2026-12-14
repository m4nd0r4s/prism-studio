//! The array tool's live preview and its path clicks (I9): a marker for every copy the panel would
//! make, drawn over the viewport as the numbers change, and the world point a click adds to a path.
//!
//! The layout comes from `prism_studio_core::array::cells` (the same numbers `Apply` writes); the
//! offsets are in the **parent's** frame, as the entity's local translation is, so a copy under a
//! rotated or scaled parent is previewed where it will land.

use bevy::math::{Affine3A, Isometry3d};
use bevy::prelude::*;
use prism_scene::spawn::SceneEntityId;
use prism_studio_core::array::{self, Plane};

use super::{OverlayGizmos, Rt, gizmo};
use crate::array_tool::Mode;
use crate::model::Studio;

const COPY: Color = Color::srgb(0.35, 0.85, 1.0);
const FIRST: Color = Color::srgb(1.0, 0.62, 0.12);
const GUIDE: Color = Color::srgba(0.35, 0.85, 1.0, 0.45);

/// The entity's world position and its parent's world matrix.
fn frame(
    ids: &Query<(&GlobalTransform, &SceneEntityId, Option<&ChildOf>)>,
    globals: &Query<&GlobalTransform>,
    entity: &str,
) -> Option<(Vec3, Affine3A)> {
    let (gt, _, parent) = ids.iter().find(|(_, id, _)| id.0 == entity)?;
    let p = parent
        .and_then(|c| globals.get(c.parent()).ok())
        .map_or(Affine3A::IDENTITY, |g| g.affine());
    Some((gt.translation(), p))
}

/// Draws a marker where every copy goes.
pub(super) fn draw(
    mut over: Gizmos<OverlayGizmos>,
    rt: Res<Rt>,
    studio: Res<Studio>,
    ids: Query<(&GlobalTransform, &SceneEntityId, Option<&ChildOf>)>,
    globals: Query<&GlobalTransform>,
) {
    let a = &studio.array;
    if !a.open || !rt.surface || rt.shown.is_none() {
        return;
    }
    let Some(entity) = a.entity.as_deref() else {
        return;
    };
    let Some((p0, parent)) = frame(&ids, &globals, entity) else {
        return;
    };
    let view = rt.view();
    let cam = &rt.cam;
    let cells = array::cells(&a.shape());
    let at = |o: [f32; 2]| p0 + parent.transform_vector3(Vec3::from(a.plane.lift(o)));
    let pts: Vec<Vec3> = cells.iter().map(|c| at(c.offset)).collect();
    // the line the copies follow
    match a.mode {
        Mode::Arc | Mode::Circle | Mode::Path => {
            for w in pts.windows(2) {
                over.line(w[0], w[1], GUIDE);
            }
            if a.mode == Mode::Circle
                && let (Some(f), Some(l)) = (pts.first(), pts.last())
            {
                over.line(*l, *f, GUIDE);
            }
        }
        Mode::Grid => {}
    }
    if a.mode == Mode::Path {
        // the points the user clicked, joined from the entity
        let mut prev = p0;
        for q in &a.points {
            let next = at(*q);
            over.line(prev, next, Color::srgba(1.0, 0.62, 0.12, 0.7));
            let k = view.world_per_px(next) * view.dpi;
            over.cross(Isometry3d::from_translation(next), k * 5.0, FIRST);
            prev = next;
        }
    }
    for (i, p) in pts.iter().enumerate() {
        let k = view.world_per_px(*p) * view.dpi;
        let col = if i == 0 { FIRST } else { COPY };
        over.circle(Isometry3d::new(*p, cam.rotation()), k * 7.0, col);
        over.cross(Isometry3d::from_translation(*p), k * 3.0, col);
    }
}

/// The offset (in the entity's parent frame, in the array's plane) of the point under `pos` on the
/// plane through the entity: what a click adds to a path. `None` if the ray misses the plane.
pub(super) fn click_offset(world: &mut World, rt: &Rt, pos: Vec2) -> Option<[f32; 2]> {
    let (plane, entity) = {
        let a = &world.resource::<Studio>().array;
        (a.plane, a.entity.clone()?)
    };
    let mut q = world.query::<(&GlobalTransform, &SceneEntityId, Option<&ChildOf>)>();
    let (p0, parent_entity) = q
        .iter(world)
        .find(|(_, id, _)| id.0 == entity)
        .map(|(gt, _, parent)| (gt.translation(), parent.map(ChildOf::parent)))?;
    let parent = parent_entity
        .and_then(|e| world.get::<GlobalTransform>(e))
        .map_or(Affine3A::IDENTITY, |g| g.affine());
    let normal = parent.transform_vector3(match plane {
        Plane::Xy => Vec3::Z,
        Plane::Xz => Vec3::Y,
    });
    let hit = gizmo::ray_plane(rt.view().ray(pos), p0, normal.normalize_or_zero())?;
    let local = parent.inverse().transform_vector3(hit - p0);
    let r = |x: f32| (x * 100.0).round() / 100.0;
    Some(match plane {
        Plane::Xy => [r(local.x), r(local.y)],
        Plane::Xz => [r(local.x), r(local.z)],
    })
}
