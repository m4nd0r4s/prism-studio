//! The **2D edit mode**: chosen when the scene shown has a `Camera2d` (and no `Camera3d`). Sprites
//! are drawn by the 2D render graph only, so the viewport then draws through an orthographic
//! `Camera2d` (the [`EditCamera2d`], layers 0 and [`LAYER_EDITOR`](super::LAYER_EDITOR), into the
//! same image as the 3D edit camera, which is off), looking straight down `-Z`.
//!
//! The camera state is still the [`EditorCamera`](super::camera::EditorCamera) (forced to
//! orthographic, no yaw or pitch), so the gizmos, the overlay and the pick camera keep working with
//! the same [`View`] maths. What differs: right or middle drag pans, the wheel zooms toward the
//! cursor, a click picks by **sprite rect** (here, on the CPU: sprites have no mesh for the pick
//! pass) and a drag on a sprite moves it in XY through the usual gizmo drag, so the commit is the
//! same one undo step ([`SceneCmd::SetTransforms`](crate::scene_model::SceneCmd)).

use bevy::math::{Affine3A, Rect, Vec2, Vec3};
use bevy::prelude::*;
use bevy::sprite::{Anchor, Sprite};
use prism_scene::spawn::{EditorLocked, SceneEntityId};

use super::camera::{EditorCamera, View};
use super::{GridGizmos, world_affine};

/// The orthographic 2D edit camera.
#[derive(Component)]
pub struct EditCamera2d;

/// How the viewport draws the scene.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditMode {
    /// The perspective / orthographic 3D edit camera.
    #[default]
    ThreeD,
    /// The orthographic `Camera2d` looking down `-Z`.
    TwoD,
}

/// The mode for a scene with (or without) 2D and 3D cameras: 2D only when it has a `Camera2d` and
/// no `Camera3d` (a scene with both is edited in 3D, where its 3D content is).
pub fn choose_mode(has_camera_2d: bool, has_camera_3d: bool) -> EditMode {
    if has_camera_2d && !has_camera_3d {
        EditMode::TwoD
    } else {
        EditMode::ThreeD
    }
}

/// The mode of the scene spawned in the world now.
pub fn scene_mode(world: &mut World) -> EditMode {
    let has2 = world
        .query_filtered::<(), (With<SceneEntityId>, With<Camera2d>)>()
        .iter(world)
        .next()
        .is_some();
    let has3 = world
        .query_filtered::<(), (With<SceneEntityId>, With<Camera3d>)>()
        .iter(world)
        .next()
        .is_some();
    choose_mode(has2, has3)
}

/// Puts the editor camera in the 2D pose: orthographic, looking down `-Z`.
pub fn pose(cam: &mut EditorCamera) {
    cam.orthographic = true;
    cam.yaw = 0.0;
    cam.pitch = 0.0;
}

/// The size a sprite is drawn at, as Bevy does: `custom_size`, else the sprite's `rect`, else the
/// atlas cell, else the image. `None` when nothing is known yet (the image is still loading).
pub fn sprite_size(
    custom: Option<Vec2>,
    rect: Option<Rect>,
    atlas_cell: Option<Vec2>,
    image: Option<Vec2>,
) -> Option<Vec2> {
    custom.or(rect.map(|r| r.size())).or(atlas_cell).or(image)
}

/// The sprite's rect in its own space: `size` around the point the anchor puts at the origin
/// (`Anchor` is `(-0.5, -0.5)` bottom left to `(0.5, 0.5)` top right, `0` the centre).
pub fn local_rect(size: Vec2, anchor: Vec2) -> Rect {
    Rect::from_center_size(-anchor * size, size)
}

/// Whether the world point `p` (on the view axis, so only x and y count) is on the sprite drawn
/// with `world_from_local` (its Transform chain, scale included) and `rect`.
pub fn hits(world_from_local: Affine3A, rect: Rect, p: Vec2) -> bool {
    let z = world_from_local.translation.z;
    let local = world_from_local
        .inverse()
        .transform_point3(Vec3::new(p.x, p.y, z));
    local.is_finite() && rect.contains(local.truncate())
}

/// The world point under an image pixel (on the plane the camera looks at).
pub fn world_at(view: &View, pos: Vec2) -> Vec2 {
    view.ray(pos).0.truncate()
}

/// Zooms toward the cursor: the world point under `pos` stays under it.
pub fn zoom_at(cam: &mut EditorCamera, amount: f32, pos: Vec2, size: Vec2) {
    let before = world_at(&cam.view(size), pos);
    cam.zoom(amount, None);
    let after = world_at(&cam.view(size), pos);
    cam.focus += (before - after).extend(0.0);
}

/// A sprite's rect in its own space, as drawn (see [`sprite_size`] and [`local_rect`]).
pub fn sprite_rect(
    s: &Sprite,
    anchor: Vec2,
    images: &Assets<Image>,
    atlases: &Assets<TextureAtlasLayout>,
) -> Option<Rect> {
    let atlas = s
        .texture_atlas
        .as_ref()
        .and_then(|a| a.texture_rect(atlases))
        .map(|r| r.as_rect().size());
    let image = images.get(&s.image).map(|i| i.size().as_vec2());
    sprite_size(s.custom_size, s.rect, atlas, image).map(|size| local_rect(size, anchor))
}

/// The four corners of `rect` through `world_from_local`, in drawing order.
pub fn rect_corners(world_from_local: Affine3A, rect: Rect) -> [Vec3; 4] {
    [
        Vec2::new(rect.min.x, rect.min.y),
        Vec2::new(rect.max.x, rect.min.y),
        Vec2::new(rect.max.x, rect.max.y),
        Vec2::new(rect.min.x, rect.max.y),
    ]
    .map(|c| world_from_local.transform_point3(c.extend(0.0)))
}

/// The sprites of the selection, for their outline: `(entity, world_from_local, rect)` of every
/// visible sprite whose nearest scene entity is selected (a prefab's child sprite outlines with
/// its instance). Sprites have no mesh, so the hull outline of 3D cannot draw them.
#[allow(clippy::type_complexity)]
pub fn selected_sprites(
    selection: &[String],
    shown: &std::collections::HashMap<String, Entity>,
    sprites: &Query<(
        Entity,
        &Sprite,
        Option<&Anchor>,
        Option<&InheritedVisibility>,
    )>,
    chain: &Query<(&Transform, Option<&ChildOf>, Option<&SceneEntityId>)>,
    images: &Assets<Image>,
    atlases: &Assets<TextureAtlasLayout>,
) -> Vec<(Entity, Affine3A, Rect)> {
    let mut out = Vec::new();
    if selection.is_empty() {
        return out;
    }
    for (e, s, anchor, vis) in sprites {
        if vis.is_some_and(|v| !v.get()) {
            continue;
        }
        // only the viewport's own scene (a preview render spawns copies elsewhere)
        let mine = owner_of(chain, e).is_some_and(|(id, at)| {
            shown.get(id) == Some(&at) && selection.iter().any(|x| x == id)
        });
        if !mine {
            continue;
        }
        if let Some(rect) = sprite_rect(
            s,
            anchor.map_or(Vec2::ZERO, Anchor::as_vec),
            images,
            atlases,
        ) {
            // the transform chain, as `world_affine` reads it (edit time: no propagation needed)
            let mut affine = Affine3A::IDENTITY;
            let mut cur = Some(e);
            while let Some((t, parent, _)) = cur.and_then(|c| chain.get(c).ok()) {
                affine = t.compute_affine() * affine;
                cur = parent.map(ChildOf::parent);
            }
            out.push((e, affine, rect));
        }
    }
    out
}

/// The id and entity of the nearest scene entity at or above `e`.
fn owner_of<'a>(
    chain: &'a Query<(&Transform, Option<&ChildOf>, Option<&SceneEntityId>)>,
    e: Entity,
) -> Option<(&'a str, Entity)> {
    let mut cur = Some(e);
    while let Some(c) = cur {
        let (_, parent, id) = chain.get(c).ok()?;
        if let Some(id) = id {
            return Some((id.0.as_str(), c));
        }
        cur = parent.map(ChildOf::parent);
    }
    None
}

/// Outlines the selected sprites in the 2D edit mode: a rect around each, from its size, anchor and
/// transform (rotation and scale included), drawn with the overlay so it stays on top.
#[allow(clippy::type_complexity)]
pub fn draw_sprite_outlines(
    mut over: Gizmos<super::OverlayGizmos>,
    rt: Res<super::Rt>,
    studio: Res<crate::Studio>,
    sprites: Query<(
        Entity,
        &Sprite,
        Option<&Anchor>,
        Option<&InheritedVisibility>,
    )>,
    chain: Query<(&Transform, Option<&ChildOf>, Option<&SceneEntityId>)>,
    images: Res<Assets<Image>>,
    atlases: Res<Assets<TextureAtlasLayout>>,
) {
    if !rt.surface || rt.shown.is_none() || rt.mode != EditMode::TwoD {
        return;
    }
    let sel = &studio.scene.selection;
    let primary = sel.last().map(String::as_str);
    for (e, affine, rect) in selected_sprites(sel, &rt.by_id, &sprites, &chain, &images, &atlases) {
        let main = owner_of(&chain, e).is_some_and(|(o, _)| Some(o) == primary);
        let color = if main {
            super::SELECTED
        } else {
            super::SELECTED.with_alpha(0.6)
        };
        let [a, b, c, d] = rect_corners(affine, rect);
        over.linestrip([a, b, c, d, a], color);
    }
}

/// The scene entity whose sprite is under the image pixel `pos`: its id and entity (a sprite
/// without an id of its own, inside a prefab, gives its nearest ancestor that has one).
pub fn pick_sprite(world: &mut World, view: &View, pos: Vec2) -> Option<(String, Entity)> {
    let p = world_at(view, pos);
    let sprites: Vec<(Entity, Sprite, Vec2, bool)> = world
        .query::<(
            Entity,
            &Sprite,
            Option<&Anchor>,
            Option<&InheritedVisibility>,
        )>()
        .iter(world)
        .map(|(e, s, a, v)| {
            (
                e,
                s.clone(),
                a.map_or(Vec2::ZERO, Anchor::as_vec),
                v.is_none_or(|v| v.get()),
            )
        })
        .collect();
    let images = world.resource::<Assets<Image>>();
    let atlases = world.resource::<Assets<TextureAtlasLayout>>();
    let mut under = Vec::new();
    for (e, s, anchor, visible) in sprites {
        if !visible {
            continue;
        }
        let Some(rect) = sprite_rect(&s, anchor, images, atlases) else {
            continue;
        };
        let a = world_affine(world, e);
        if hits(a, rect, p) {
            under.push((e, a.translation.z));
        }
    }
    // Nearest-first, so a locked top sprite does not hide the one under it.
    under.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (e, _) in under {
        let mut cur = Some(e);
        while let Some(c) = cur {
            if let Some(id) = world.get::<SceneEntityId>(c) {
                if world.get::<EditorLocked>(c).is_some() {
                    break;
                }
                return Some((id.0.clone(), c));
            }
            cur = world.get::<ChildOf>(c).map(ChildOf::parent);
        }
    }
    None
}

/// The 2D grid: lines in the XY plane around the focus, by tens, and the X and Y axes.
pub fn draw_grid(g: &mut Gizmos<GridGizmos>, cam: &EditorCamera) {
    let height = 2.0 * (cam.fov_y * 0.5).tan() * cam.distance;
    // about 10 to 100 fine lines up the view
    let step = 10f32.powf((height / 10.0).max(1e-3).log10().floor());
    let coarse = step * 10.0;
    let reach = height * 1.5;
    let snap = |v: f32, s: f32| (v / s).round() * s;
    let (cx, cy) = (snap(cam.focus.x, coarse), snap(cam.focus.y, coarse));
    for (s, a) in [(step, 0.12), (coarse, 0.3)] {
        let cells = (reach / s).ceil() as i32;
        let extent = cells as f32 * s;
        let color = Color::srgba(0.62, 0.64, 0.72, a);
        for i in -cells..=cells {
            let off = i as f32 * s;
            g.line(
                Vec3::new(cx + off, cy - extent, 0.0),
                Vec3::new(cx + off, cy + extent, 0.0),
                color,
            );
            g.line(
                Vec3::new(cx - extent, cy + off, 0.0),
                Vec3::new(cx + extent, cy + off, 0.0),
                color,
            );
        }
    }
    let l = reach * 2.0 + cam.focus.truncate().length();
    g.line(
        Vec3::new(-l, 0.0, 0.0),
        Vec3::new(l, 0.0, 0.0),
        super::AXIS_COLORS[0].with_alpha(0.7),
    );
    g.line(
        Vec3::new(0.0, -l, 0.0),
        Vec3::new(0.0, l, 0.0),
        super::AXIS_COLORS[1].with_alpha(0.7),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::Quat;

    #[test]
    fn a_scene_with_only_a_2d_camera_is_edited_in_2d() {
        assert_eq!(choose_mode(true, false), EditMode::TwoD);
        assert_eq!(choose_mode(false, false), EditMode::ThreeD);
        assert_eq!(choose_mode(false, true), EditMode::ThreeD);
        assert_eq!(choose_mode(true, true), EditMode::ThreeD);
    }

    #[test]
    fn the_size_is_custom_then_rect_then_atlas_cell_then_image() {
        let r = Rect::new(0.0, 0.0, 8.0, 4.0);
        let (c, a, i) = (
            Vec2::splat(3.0),
            Vec2::new(16.0, 16.0),
            Vec2::new(64.0, 32.0),
        );
        assert_eq!(sprite_size(Some(c), Some(r), Some(a), Some(i)), Some(c));
        assert_eq!(sprite_size(None, Some(r), Some(a), Some(i)), Some(r.size()));
        assert_eq!(sprite_size(None, None, Some(a), Some(i)), Some(a));
        assert_eq!(sprite_size(None, None, None, Some(i)), Some(i));
        assert_eq!(sprite_size(None, None, None, None), None);
    }

    #[test]
    fn the_anchor_moves_the_rect_off_the_origin() {
        let s = Vec2::new(20.0, 10.0);
        assert_eq!(local_rect(s, Vec2::ZERO), Rect::new(-10.0, -5.0, 10.0, 5.0));
        // bottom left anchor: the sprite is up and to the right of its origin
        assert_eq!(
            local_rect(s, Vec2::new(-0.5, -0.5)),
            Rect::new(0.0, 0.0, 20.0, 10.0)
        );
        assert_eq!(
            local_rect(s, Vec2::new(0.0, 0.5)),
            Rect::new(-10.0, -10.0, 10.0, 0.0)
        );
    }

    #[test]
    fn the_hit_follows_translation_scale_and_rotation() {
        let rect = local_rect(Vec2::new(16.0, 16.0), Vec2::ZERO);
        let t = |tr: Transform| tr.compute_affine();
        let at = Transform::from_xyz(100.0, 50.0, 2.0);
        assert!(hits(t(at), rect, Vec2::new(107.0, 43.0)));
        assert!(!hits(t(at), rect, Vec2::new(109.0, 50.0)));
        // scaled 3 times: 24 out is still on it
        let big = at.with_scale(Vec3::new(3.0, 3.0, 1.0));
        assert!(hits(t(big), rect, Vec2::new(123.0, 50.0)));
        assert!(!hits(t(big), rect, Vec2::new(125.0, 50.0)));
        // mirrored (negative scale) is still a hit
        let flip = at.with_scale(Vec3::new(-1.0, 1.0, 1.0));
        assert!(hits(t(flip), rect, Vec2::new(93.0, 50.0)));
        // turned 45 degrees: the corner direction reaches farther
        let turned = at.with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_4));
        assert!(hits(t(turned), rect, Vec2::new(110.5, 50.0)));
        assert!(!hits(t(turned), rect, Vec2::new(108.0, 58.0)));
    }

    #[test]
    fn zooming_keeps_the_point_under_the_cursor() {
        let mut cam = EditorCamera::default();
        pose(&mut cam);
        cam.focus = Vec3::new(10.0, 20.0, 0.0);
        cam.distance = 300.0;
        let size = Vec2::new(800.0, 600.0);
        let pos = Vec2::new(650.0, 120.0);
        let before = world_at(&cam.view(size), pos);
        zoom_at(&mut cam, 3.0, pos, size);
        let after = world_at(&cam.view(size), pos);
        assert!(cam.distance < 300.0);
        assert!(before.distance(after) < 1e-2, "{before} {after}");
    }

    #[test]
    fn the_outline_corners_follow_the_transform() {
        let rect = local_rect(Vec2::new(20.0, 10.0), Vec2::new(-0.5, -0.5));
        let a = Transform::from_xyz(5.0, 7.0, 1.0)
            .with_scale(Vec3::new(2.0, 1.0, 1.0))
            .compute_affine();
        let c = rect_corners(a, rect);
        assert_eq!(c[0], Vec3::new(5.0, 7.0, 1.0));
        assert_eq!(c[2], Vec3::new(45.0, 17.0, 1.0));
    }

    #[test]
    fn the_2d_pose_looks_down_minus_z() {
        let mut cam = EditorCamera::default();
        pose(&mut cam);
        assert!(cam.forward().distance(Vec3::NEG_Z) < 1e-6);
        assert!(cam.orthographic);
    }
}
