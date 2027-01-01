//! `prism.sea`: an open sea to sail on. It adds
//!
//! * [`Sea`], the surface: give it to one empty entity, its height is the sea level;
//! * [`Floats`], for whatever rides the waves (a boat, a buoy, a barrel);
//! * the Gobo host module `sea` (`height`, `set_waves`, `set_wind`).
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy_gobo::{GoboAppExt, GoboRuntime, HostCtx, ScriptSet};
use bevy_prism::prelude::*;
use gobo::EntityId;

pub mod waves;

/// The sea. One entity of the scene has it; the surface follows the camera, so it has no end.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
#[require(Transform, Visibility)]
pub struct Sea {
    /// Height of the waves (1 is about a metre from the mean level to a crest).
    pub waves: f32,
    /// Where the wind blows to, in degrees (0 is +x, 90 is +z).
    pub wind: f32,
    /// Foam on the crests, 0 to 1.
    pub foam: f32,
    /// Foam where the water meets the land, 0 to 1.
    pub shore: f32,
    /// Small ripples in the light.
    pub ripples: f32,
    pub deep: Color,
    pub shallow: Color,
    pub foam_color: Color,
    /// The sky the water reflects.
    pub horizon: Color,
    pub zenith: Color,
    /// How bright that sky is: 0.7 by day, near 0 at night.
    pub sky_light: f32,
}

impl Default for Sea {
    fn default() -> Self {
        Self {
            waves: 0.8,
            wind: 35.0,
            foam: 0.7,
            shore: 1.0,
            ripples: 1.0,
            deep: Color::srgb(0.05, 0.44, 0.54),
            shallow: Color::srgb(0.30, 0.68, 0.64),
            foam_color: Color::srgb(0.95, 0.96, 0.94),
            horizon: Color::srgb(0.75, 0.82, 0.84),
            zenith: Color::srgb(0.38, 0.56, 0.68),
            sky_light: 0.7,
        }
    }
}

impl Sea {
    fn wind_dir(&self) -> Vec2 {
        Vec2::from_angle(self.wind.to_radians())
    }
}

/// Rides the waves of the [`Sea`]: height, pitch and roll follow the water. Move it over the ground plane and
/// turn it with `heading`; the package writes the rotation and the height.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
#[require(Transform)]
pub struct Floats {
    /// Bow to stern, in metres (the bow is -Z).
    pub length: f32,
    /// Side to side, in metres.
    pub beam: f32,
    /// How far its origin is under the water line.
    pub draft: f32,
    /// Which way it faces, in radians about Y (0 faces -Z).
    pub heading: f32,
    /// Extra roll, in radians (leaning into a turn).
    pub lean: f32,
    /// Seconds to follow a wave: a heavy hull is slow.
    pub lag: f32,
    /// How strong a wake it leaves at speed, 0 for none. One body at a time draws a wake.
    pub wake: f32,
}

impl Default for Floats {
    fn default() -> Self {
        Self { length: 6.0, beam: 2.0, draft: 0.0, heading: 0.0, lean: 0.0, lag: 0.25, wake: 0.0 }
    }
}

#[derive(Component)]
struct FloatState {
    at: Vec3,
    speed: f32,
}

#[derive(SurfaceMaterial, Asset, TypePath, Clone)]
#[material(shader = "packages/prism_sea/materials/sea.wesl", prepass = false, shadows = false, render_method = Forward)]
pub struct SeaMaterial {
    #[param]
    deep: LinearRgba,
    #[param]
    shallow: LinearRgba,
    #[param]
    foam: LinearRgba,
    #[param]
    horizon: LinearRgba,
    #[param]
    zenith: LinearRgba,
    /// `xy` the wind's direction, `z` the height of the waves.
    #[param]
    wind: Vec4,
    /// `xy` the centre of the fine grid, `z` half its size.
    #[param]
    grid: Vec4,
    /// `x` crests, `y` ripples, `z` shore, `w` light of the sky.
    #[param]
    foam_amount: Vec4,
    /// `xy` where the boat is, `zw` which way it goes.
    #[param]
    boat: Vec4,
    /// `x` strength of the wake, `y` length of the hull.
    #[param]
    wake: Vec4,
}

#[derive(Component)]
struct SeaSurface(Entity);

const CELLS: u32 = 300;
const CELL: f32 = 1.2;
const HALF: f32 = CELLS as f32 * CELL * 0.5;
const FAR: f32 = 6000.0;
const BED: f32 = 60.0;

/// A fine grid with a skirt out to the horizon, in one mesh.
fn sea_mesh() -> Mesh {
    let n = CELLS + 3;
    let coord = |i: u32| match i {
        0 => -FAR,
        i if i == n - 1 => FAR,
        i => (i - 1) as f32 * CELL - HALF,
    };
    let mut positions = Vec::with_capacity((n * n) as usize);
    for z in 0..n {
        for x in 0..n {
            positions.push([coord(x), 0.0, coord(z)]);
        }
    }
    let mut indices = Vec::with_capacity(((n - 1) * (n - 1) * 6) as usize);
    for z in 0..n - 1 {
        for x in 0..n - 1 {
            let a = z * n + x;
            indices.extend([a, a + n, a + 1, a + 1, a + n, a + n + 1]);
        }
    }
    let count = positions.len();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; count])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32, 0.0]; count])
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_indices(Indices::U32(indices))
}

fn material_of(sea: &Sea) -> SeaMaterial {
    let dir = sea.wind_dir();
    SeaMaterial {
        deep: sea.deep.to_linear(),
        shallow: sea.shallow.to_linear(),
        foam: sea.foam_color.to_linear(),
        horizon: sea.horizon.to_linear(),
        zenith: sea.zenith.to_linear(),
        wind: Vec4::new(dir.x, dir.y, sea.waves, 0.0),
        grid: Vec4::new(0.0, 0.0, HALF, 0.0),
        foam_amount: Vec4::new(sea.foam, sea.ripples, sea.shore, sea.sky_light),
        boat: Vec4::new(0.0, 0.0, 0.0, -1.0),
        wake: Vec4::ZERO,
    }
}

fn spawn_surface(mut commands: Commands, seas: Query<(Entity, &Sea), Added<Sea>>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<SeaMaterial>>, mut standard: ResMut<Assets<StandardMaterial>>) {
    for (e, sea) in &seas {
        // not a child: it follows the camera, whatever the entity of the sea is under
        commands.spawn((
            Name::new("Sea surface"),
            SeaSurface(e),
            Mesh3d(meshes.add(sea_mesh())),
            MeshMaterial3d(materials.add(material_of(sea))),
            NotShadowCaster,
            NoFrustumCulling,
            // the bottom of the deep sea: the water reads the depth under it, and without any it is not lit by the sun
            children![(
                Name::new("Sea bed"),
                Mesh3d(meshes.add(Plane3d::default().mesh().size(FAR * 2.0, FAR * 2.0))),
                MeshMaterial3d(standard.add(StandardMaterial { base_color: Color::BLACK, perceptual_roughness: 1.0, reflectance: 0.0, ..default() })),
                Transform::from_xyz(0.0, -BED, 0.0),
                NotShadowCaster,
            )],
        ));
    }
}

#[allow(clippy::type_complexity)]
fn sync_surface(
    mut commands: Commands,
    seas: Query<(&Sea, &GlobalTransform)>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    floats: Query<(&Floats, &FloatState)>,
    mut surfaces: Query<(Entity, &SeaSurface, &mut Transform, &MeshMaterial3d<SeaMaterial>)>,
    mut materials: ResMut<Assets<SeaMaterial>>,
) {
    let eye = cameras.iter().find(|(c, _)| c.is_active).map_or(Vec3::ZERO, |(_, t)| t.translation());
    for (e, of, mut tf, handle) in &mut surfaces {
        let Ok((sea, at)) = seas.get(of.0) else {
            commands.entity(e).despawn();
            continue;
        };
        // whole cells, so that the vertices stay on the same points of the water
        let centre = (eye.xz() / CELL).round() * CELL;
        tf.translation = Vec3::new(centre.x, at.translation().y, centre.y);
        let Some(mut m) = materials.get_mut(&handle.0) else { continue };
        let mut next = material_of(sea);
        next.grid = Vec4::new(centre.x, centre.y, HALF, 0.0);
        if let Some((f, s)) = floats.iter().find(|(f, _)| f.wake > 0.0) {
            let fwd = Quat::from_rotation_y(f.heading) * Vec3::NEG_Z;
            next.boat = Vec4::new(s.at.x, s.at.z, fwd.x, fwd.z);
            next.wake = Vec4::new(f.wake * (s.speed / 7.0).clamp(0.0, 1.0), f.length, 0.0, 0.0);
        }
        *m = next;
    }
}

/// Height and slope of the water at a point of the world, if there is a sea.
fn sample(sea: &Sea, level: f32, p: Vec2, t: f32) -> Vec3 {
    let w = waves::waves(p, t, sea.wind_dir()) * sea.waves;
    Vec3::new(w.x + level, w.y, w.z)
}

fn float_bodies(mut commands: Commands, time: Res<Time>, seas: Query<(&Sea, &GlobalTransform)>, mut bodies: Query<(Entity, &Floats, &mut Transform, Option<&mut FloatState>)>) {
    let Some((sea, at)) = seas.iter().next() else { return };
    let (level, t, dt) = (at.translation().y, time.elapsed_secs_wrapped(), time.delta_secs());
    for (e, f, mut tf, state) in &mut bodies {
        let turn = Quat::from_rotation_y(f.heading);
        let at = tf.translation;
        let h = |v: Vec3| {
            let q = at + turn * v;
            sample(sea, level, q.xz(), t).x
        };
        let (bow, stern) = (h(Vec3::NEG_Z * f.length * 0.4), h(Vec3::Z * f.length * 0.4));
        let (port, star) = (h(Vec3::NEG_X * f.beam * 0.5), h(Vec3::X * f.beam * 0.5));
        let y = (bow + stern + port + star) * 0.25 - f.draft;
        let pitch = ((bow - stern) / (f.length * 0.8).max(0.1)).atan();
        let roll = ((star - port) / f.beam.max(0.1)).atan() * 0.7 + f.lean;
        let goal = turn * Quat::from_rotation_x(pitch) * Quat::from_rotation_z(roll);
        let k = if f.lag > 0.0 && state.is_some() { 1.0 - (-dt / f.lag).exp() } else { 1.0 };
        tf.translation.y += (y - tf.translation.y) * k;
        tf.rotation = tf.rotation.slerp(goal, k);
        match state {
            Some(mut s) => {
                if dt > 0.0 {
                    let v = (at.xz() - s.at.xz()).length() / dt;
                    s.speed += (v - s.speed) * (1.0 - (-dt / 0.4).exp());
                }
                s.at = at;
            }
            None => {
                commands.entity(e).insert(FloatState { at, speed: 0.0 });
            }
        }
    }
}

/// The `sea` module: what scripts can call.
pub struct Api;
#[gobo::module(name = "sea", ctx = HostCtx)]
impl Api {
    /// How high the water is at `x`, `z` now (0 without a `Sea`).
    pub fn height(ctx: &mut HostCtx, x: f64, z: f64) -> f64 {
        let world = ctx.world();
        let t = world.resource::<Time>().elapsed_secs_wrapped();
        let mut q = world.query::<(&Sea, &GlobalTransform)>();
        q.iter(world).next().map_or(0.0, |(s, g)| sample(s, g.translation().y, Vec2::new(x as f32, z as f32), t).x as f64)
    }
    /// The height of the waves (the `waves` of the `Sea`).
    pub fn set_waves(ctx: &mut HostCtx, waves: f64) {
        let world = ctx.world();
        for mut s in world.query::<&mut Sea>().iter_mut(world) {
            s.waves = waves as f32;
        }
    }
    /// How bright the sky in the water is: 1 by day, near 0 at night.
    pub fn set_sky_light(ctx: &mut HostCtx, light: f64) {
        let world = ctx.world();
        for mut s in world.query::<&mut Sea>().iter_mut(world) {
            s.sky_light = light.max(0.0) as f32;
        }
    }
    /// Turns the wind (degrees). The swell turns with it at once: do it slowly.
    pub fn set_wind(ctx: &mut HostCtx, degrees: f64) {
        let world = ctx.world();
        for mut s in world.query::<&mut Sea>().iter_mut(world) {
            s.wind = degrees as f32;
        }
    }
    /// Turns a floating body to `heading` (radians, 0 faces -Z) leaning by `lean`.
    pub fn steer(ctx: &mut HostCtx, e: EntityId, heading: f64, lean: f64) {
        if let Some(mut f) = ctx.world().get_mut::<Floats>(Entity::from_bits(e.0)) {
            f.heading = heading as f32;
            f.lean = lean as f32;
        }
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.sea: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        // its colours do not cross into Gobo yet: scenes and the Studio see it, scripts use the module
        app.register_type::<Sea>();
        app.register_gobo_reflected::<Floats>();
        app.add_systems(Update, float_bodies.after(ScriptSet::Update));
        // a headless app (tests, tools) has no renderer: the bodies float, nothing is drawn
        if app.is_plugin_added::<bevy::pbr::PbrPlugin>() {
            app.add_surface_material::<SeaMaterial>();
            app.add_systems(PostUpdate, (spawn_surface, sync_surface).chain().before(TransformSystems::Propagate));
        }
    }
}

/// The text of `scripts/host.goboi`: the interface of the components and of `sea` for the language server.
pub fn interface() -> String {
    let mut app = App::new();
    app.register_type::<Floats>();
    let registry = app.world().resource::<AppTypeRegistry>().read();
    let of = |id| bevy_gobo::ReflectCodec::goboi_of(&registry, id).expect("crosses into Gobo");
    format!(
        "// The interface of prism.sea (made by `cargo test` in crate/): its components and the sea module.\n{}{}",
        of(std::any::TypeId::of::<Floats>()),
        Api::module().goboi()
    )
}
