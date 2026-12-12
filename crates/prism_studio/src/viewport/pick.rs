//! Picking by an ID buffer, and the selection outline: both are one shared material that reads a
//! [`MeshTag`] (bead `prism-studio-nq1.26`, from spike (b)).
//!
//! **Proxies.** When a scene is spawned, every entity that is not locked gets a child on the pick
//! layer: the same mesh (or a small sphere for a light, a camera, an empty), the shared
//! [`PickMaterial`] and a `MeshTag` that is its place in the table (`1..`, 0 is the sky). A hidden
//! entity hides its proxy, a locked one has none (a click goes through it).
//!
//! **The pass.** The pick camera is **off** between clicks: it costs nothing. A click turns it on
//! for one frame with a *sub view* of the edit camera (`SubCameraView`: only the 5 by 5 pixels
//! around the click are rendered, into a 5 by 5 image), the next frame reads that image back with a
//! `Screenshot` (25 pixels, not the whole frame) and turns it off. The centre pixel wins; if it is
//! the sky, the nearest of the 24 around it does (a thin object is not missed by a pixel).
//!
//! **The outline.** A selected mesh gets a child on the editor layer with the hull material: its
//! front faces culled and its vertices pushed out along the normals on the screen (`hull.wesl`).

use bevy::asset::AssetPath;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{Hdr, ImageRenderTarget, RenderTarget, SubCameraView};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::light::NotShadowCaster;
use bevy::mesh::MeshTag;
use bevy::pbr::wireframe::NoWireframe;
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::reflect::TypePath;
use bevy::render::render_resource::{
    AsBindGroup, Face, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::shader::ShaderRef;
use prism_scene::spawn::{EditorLocked, SceneEntityId};

use super::{LAYER_EDITOR, LAYER_PICK, Rt};
use crate::model::Studio;
use crate::ownership::{EditorAssets, EditorOwned};

/// The pick image is this many pixels square (the click's neighbourhood).
pub const PICK_SIDE: u32 = 5;
/// A pick that finds its pass not rendered asks again for this many frames before it says sky.
const RETRY_FRAMES: u32 = 3_600;

/// The selection outline's material: a hull with its front faces culled.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug, Default)]
pub struct HullMaterial {
    #[uniform(0)]
    _unused: LinearRgba,
}

impl Material for HullMaterial {
    fn vertex_shader() -> ShaderRef {
        ShaderRef::Path(AssetPath::from(
            "embedded://prism_studio/viewport/hull.wesl",
        ))
    }
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(AssetPath::from(
            "embedded://prism_studio/viewport/hull.wesl",
        ))
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = Some(Face::Front);
        Ok(())
    }
}

/// The material of a pick proxy and of the sky: flat colour, both sides, no fog.
pub fn pick_standard(color: LinearRgba) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::LinearRgba(color),
        unlit: true,
        cull_mode: None,
        fog_enabled: false,
        ..default()
    }
}

/// A pick proxy.
#[derive(Component)]
pub struct PickProxy;

/// A selection outline hull, and the entity it outlines.
#[derive(Component)]
pub struct OutlineHull {
    /// The selected entity.
    pub of: Entity,
}

/// The pick camera.
#[derive(Component)]
pub struct PickCamera;

/// Where a pick is.
#[derive(Default)]
pub struct PickState {
    /// A click waiting to be armed.
    pub request: Option<PickRequest>,
    phase: Phase,
    /// What the readback of the last pass said.
    pub readback: Option<PickRead>,
    /// Frames the camera still draws to compile its pipeline before the first click.
    pub warm: u32,
    /// Milliseconds from the click to the answer, the last time.
    pub last_ms: f32,
    /// Frames from the click to the answer, the last time.
    pub last_frames: u32,
    /// Picks done.
    pub done: u32,
    /// Frames seen (a counter for the latency in frames).
    pub frame: u32,
}

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    /// The camera drew this frame; read it next.
    Armed(PickRequest),
    /// The readback is on its way.
    Reading(PickRequest),
}

/// What the 5 by 5 image says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickRead {
    /// The tag of the nearest object under the click.
    Tag(u32),
    /// The pass ran and nothing is there: the sky.
    Sky,
    /// The pass did not run (its pipeline is still compiling): every pixel, alpha included, is 0,
    /// where a pass that ran leaves alpha at 255 (the sky proxy is always drawn).
    NotRendered,
}

/// A click that wants to know what is under it.
#[derive(Clone, Copy, Debug)]
pub struct PickRequest {
    /// The pixel, in the image.
    pub pos: Vec2,
    /// `Ctrl` or `Shift` was held: add to the selection.
    pub extend: bool,
    /// When the click came.
    pub at: std::time::Instant,
    /// The frame it came in.
    pub frame: u32,
}

impl PickState {
    /// Whether a pick is in flight (the loop must keep running until it ends).
    pub fn busy(&self) -> bool {
        self.request.is_some() || !matches!(self.phase, Phase::Idle) || self.warm > 0
    }

    /// Asks what is under `pos`.
    pub fn ask(&mut self, pos: Vec2, extend: bool) {
        self.request = Some(PickRequest {
            pos,
            extend,
            at: std::time::Instant::now(),
            frame: self.frame,
        });
    }
}

/// The pick camera's image.
pub fn pick_image() -> Image {
    let mut img = Image::new_target_texture(
        PICK_SIDE,
        PICK_SIDE,
        bevy::render::render_resource::TextureFormat::Rgba8Unorm,
        None,
    );
    img.asset_usage = bevy::asset::RenderAssetUsages::default();
    img.texture_descriptor.usage |= bevy::render::render_resource::TextureUsages::COPY_SRC;
    img
}

/// The components of the pick camera (inactive; the pass turns it on).
pub fn pick_camera(target: Handle<Image>) -> impl Bundle {
    (
        EditorOwned,
        PickCamera,
        Name::new("viewport pick camera"),
        Camera3d::default(),
        Camera {
            order: -6,
            is_active: false,
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..default()
        },
        RenderTarget::Image(ImageRenderTarget {
            handle: target,
            scale_factor: 1.0,
        }),
        RenderLayers::layer(LAYER_PICK),
        Msaa::Off,
        Hdr,
        Tonemapping::None,
        DebandDither::Disabled,
    )
}

/// Builds the pick table and the proxies of the scene that was just spawned (and the id lookup).
/// Runs when the spawn moved; the old proxies went with the old entities.
pub fn index_scene(world: &mut World) {
    let (spawned, spawn_gen) = {
        let s = &world.resource::<Studio>().scene;
        (s.spawned_at.clone(), s.spawn_gen)
    };
    if world.resource::<Rt>().built_gen == spawn_gen {
        return;
    }
    let items: Vec<(Entity, String, Option<Handle<Mesh>>, bool)> = world
        .query::<(Entity, &SceneEntityId, Option<&Mesh3d>, Has<EditorLocked>)>()
        .iter(world)
        .map(|(e, id, m, locked)| (e, id.0.clone(), m.map(|m| m.0.clone()), locked))
        .collect();
    let marker = world.resource::<Rt>().marker_mesh.clone();
    let layers = RenderLayers::layer(LAYER_PICK);
    let mut table = Vec::with_capacity(items.len());
    let mut by_id = std::collections::HashMap::with_capacity(items.len());
    world.resource_scope(|world, mut editor: Mut<EditorAssets>| {
        world.resource_scope(|world, mut mats: Mut<Assets<StandardMaterial>>| {
            for (e, id, mesh, locked) in items {
                by_id.insert(id.clone(), e);
                if locked {
                    continue;
                }
                table.push(id);
                let tag = table.len() as u32;
                let mesh = mesh.unwrap_or_else(|| marker.clone());
                // The tag is the colour: an unlit material whose linear colour holds its three
                // bytes (the pick camera is HDR and does not tone map, so they come back exact).
                let color = LinearRgba::new(
                    (tag & 255) as f32 / 255.0,
                    ((tag >> 8) & 255) as f32 / 255.0,
                    ((tag >> 16) & 255) as f32 / 255.0,
                    1.0,
                );
                let mat = editor.add(&mut mats, pick_standard(color));
                world.spawn((
                    EditorOwned,
                    PickProxy,
                    Mesh3d(mesh),
                    MeshMaterial3d(mat),
                    layers.clone(),
                    NotShadowCaster,
                    NoWireframe,
                    ChildOf(e),
                ));
            }
        })
    });
    let mut rt = world.resource_mut::<Rt>();
    rt.table = table;
    rt.by_id = by_id;
    rt.built_for = spawned;
    rt.built_gen = spawn_gen;
    // Draw the pick pass a few frames with nothing to read, so its pipelines exist before the
    // first click (a pipeline that is still compiling draws nothing).
    rt.pick.warm = 3;
    rt.outlines.clear();
    rt.outline_key = None;
}

/// Runs the pick pass: arm on a request, read the next frame, resolve the answer. Returns the
/// finished pick (the scene entity id under the click, if any) for the input system to select.
pub fn run_pass(world: &mut World) -> Option<(PickRequest, Option<String>)> {
    world.resource_mut::<Rt>().pick.frame += 1;
    let size = world.resource::<Rt>().size;
    let frame = world.resource::<Rt>().pick.frame;
    let mut finished = None;
    let phase = std::mem::take(&mut world.resource_mut::<Rt>().pick.phase);
    let readback = world.resource_mut::<Rt>().pick.readback.take();
    let (cam, img) = {
        let rt = world.resource::<Rt>();
        (rt.pick_cam, rt.targets.pick.clone())
    };
    let set_view = |world: &mut World, active: bool, offset: Option<Vec2>| {
        if let Some(mut c) = world.get_mut::<Camera>(cam) {
            if c.is_active != active {
                c.is_active = active;
            }
            c.sub_camera_view = offset.map(|o| SubCameraView {
                full_size: size,
                offset: o,
                size: UVec2::splat(PICK_SIDE),
            });
        }
    };
    let next = match phase {
        Phase::Idle => {
            let (req, warm) = {
                let p = &mut world.resource_mut::<Rt>().pick;
                (p.request.take(), p.warm)
            };
            if let Some(req) = req {
                debug!("viewport pick: armed at {:?} (view {size})", req.pos);
                let half = (PICK_SIDE / 2) as f32;
                set_view(world, true, Some(req.pos.floor() - Vec2::splat(half)));
                Phase::Armed(req)
            } else if warm > 0 {
                world.resource_mut::<Rt>().pick.warm -= 1;
                set_view(world, true, Some(Vec2::ZERO));
                Phase::Idle
            } else {
                set_view(world, false, None);
                Phase::Idle
            }
        }
        Phase::Armed(req) => {
            // The camera drew last frame: read what it drew, and stop it.
            world.spawn(Screenshot::image(img)).observe(
                |e: On<ScreenshotCaptured>, mut rt: ResMut<Rt>| {
                    rt.pick.readback = Some(decode(&e.image));
                },
            );
            // Still on: it draws the same picture again while the copy is made (as spike (b) did).
            Phase::Reading(req)
        }
        Phase::Reading(req) => match readback {
            Some(PickRead::NotRendered) if req.frame + RETRY_FRAMES > frame => {
                // The pass has not run yet (its shader is still compiling, which takes long in a
                // cold start): ask again, the click keeps its time.
                world.resource_mut::<Rt>().pick.request = Some(req);
                Phase::Idle
            }
            Some(read) => {
                debug!("viewport pick: read {read:?}");
                let id = match read {
                    PickRead::Tag(t) => world
                        .resource::<Rt>()
                        .table
                        .get((t as usize).wrapping_sub(1))
                        .cloned(),
                    _ => None,
                };
                let p = &mut world.resource_mut::<Rt>().pick;
                p.last_ms = req.at.elapsed().as_secs_f32() * 1000.0;
                p.last_frames = p.frame - req.frame;
                p.done += 1;
                finished = Some((req, id));
                Phase::Idle
            }
            None => Phase::Reading(req),
        },
    };
    world.resource_mut::<Rt>().pick.phase = next;
    finished
}

/// The tag under the click: the centre pixel, or the nearest non-empty one around it.
pub fn decode(image: &Image) -> PickRead {
    let Some(data) = image.data.as_ref() else {
        return PickRead::NotRendered;
    };
    let (w, h) = (image.width() as i32, image.height() as i32);
    let at = |x: i32, y: i32| -> (u32, u8) {
        let o = ((y * w + x) * 4) as usize;
        match data.get(o..o + 4) {
            Some(p) => (
                u32::from(p[0]) | (u32::from(p[1]) << 8) | (u32::from(p[2]) << 16),
                p[3],
            ),
            None => (0, 0),
        }
    };
    let (cx, cy) = (w / 2, h / 2);
    let mut best: Option<(i32, u32)> = None;
    let mut drawn = false;
    for y in 0..h {
        for x in 0..w {
            let (tag, alpha) = at(x, y);
            drawn |= alpha != 0;
            if tag == 0 {
                continue;
            }
            let d = (x - cx).pow(2) + (y - cy).pow(2);
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, tag));
            }
        }
    }
    match best {
        Some((_, t)) => PickRead::Tag(t),
        None if drawn => PickRead::Sky,
        None => PickRead::NotRendered,
    }
}

/// Keeps one outline hull on each selected mesh (and none elsewhere). Runs when the selection or
/// the spawned scene changed.
pub fn sync_outline(world: &mut World) {
    let (selection, spawn_gen) = {
        let s = world.resource::<Studio>();
        (s.scene.selection.clone(), s.scene.spawn_gen)
    };
    let key = (selection.clone(), spawn_gen);
    {
        let rt = world.resource::<Rt>();
        if rt.outline_key.as_ref() == Some(&key) {
            return;
        }
    }
    let primary = selection.last().cloned();
    let (hull_mat, by_id, old) = {
        let rt = world.resource::<Rt>();
        (
            rt.hull_material.clone(),
            rt.by_id.clone(),
            rt.outlines.clone(),
        )
    };
    for (_, hull) in old {
        if let Ok(e) = world.get_entity_mut(hull) {
            e.despawn();
        }
    }
    let mut outlines = std::collections::HashMap::new();
    for id in &selection {
        let Some(&e) = by_id.get(id) else { continue };
        let Some(mesh) = world.get::<Mesh3d>(e).map(|m| m.0.clone()) else {
            continue;
        };
        let tag = u32::from(primary.as_deref() != Some(id.as_str())) + 1;
        let hull = world
            .spawn((
                EditorOwned,
                OutlineHull { of: e },
                Mesh3d(mesh),
                MeshMaterial3d(hull_mat.clone()),
                MeshTag::new(tag),
                RenderLayers::layer(LAYER_EDITOR),
                NotShadowCaster,
                NoWireframe,
                ChildOf(e),
            ))
            .id();
        outlines.insert(e, hull);
    }
    let mut rt = world.resource_mut::<Rt>();
    rt.outlines = outlines;
    rt.outline_key = Some(key);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

    fn image(pixels: &[(u32, u32, u32)]) -> Image {
        let mut data = vec![0u8; (PICK_SIDE * PICK_SIDE * 4) as usize];
        for &(x, y, tag) in pixels {
            let o = ((y * PICK_SIDE + x) * 4) as usize;
            data[o] = (tag & 255) as u8;
            data[o + 1] = ((tag >> 8) & 255) as u8;
            data[o + 2] = ((tag >> 16) & 255) as u8;
            data[o + 3] = 255;
        }
        Image::new(
            Extent3d {
                width: PICK_SIDE,
                height: PICK_SIDE,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::default(),
        )
    }

    #[test]
    fn the_centre_pixel_wins_then_the_nearest_around_it() {
        assert_eq!(decode(&image(&[(2, 2, 7), (0, 0, 9)])), PickRead::Tag(7));
        // The sky in the middle: the nearest object pixel.
        assert_eq!(decode(&image(&[(3, 2, 4), (0, 0, 9)])), PickRead::Tag(4));
    }

    #[test]
    fn a_pass_that_ran_with_nothing_there_is_sky_and_one_that_did_not_run_is_not() {
        // A pixel the sky proxy drew: tag 0, alpha 255.
        assert_eq!(decode(&image(&[(0, 0, 0)])), PickRead::Sky);
        // Nothing written at all: the pass did not run.
        assert_eq!(decode(&image(&[])), PickRead::NotRendered);
    }

    #[test]
    fn a_tag_uses_all_three_bytes() {
        assert_eq!(decode(&image(&[(2, 2, 70_000)])), PickRead::Tag(70_000));
        assert_eq!(decode(&image(&[(2, 2, 300)])), PickRead::Tag(300));
    }
}
