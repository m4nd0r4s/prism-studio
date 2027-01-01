//! `prism.rope`: a rope that hangs between two entities and follows them. [`Rope`] goes on an entity with a material and makes the
//! mesh; the Gobo host module `rope` ties, unties and hauls it in. It is drawn, not simulated.
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx, ScriptSet};
use gobo::EntityId;

/// A rope. Its entity needs a material; where it stands does not matter.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
#[require(Transform, Visibility, Ends)]
pub struct Rope {
    /// The names of the two entities it is tied to. Empty: a script ties it.
    pub from: String,
    pub to: String,
    /// In metres. Longer than the way between its ends, it sags.
    pub length: f32,
    pub radius: f32,
}

impl Default for Rope {
    fn default() -> Self {
        Self { from: String::new(), to: String::new(), length: 5.0, radius: 0.02 }
    }
}

/// What it is tied to now.
#[derive(Component, Default, Clone, Copy, Debug)]
pub struct Ends(pub Option<(Entity, Entity)>);

const LINKS: usize = 20;
const SIDES: usize = 6;

/// The points of a rope of `length` between `a` and `b`: a parabola as deep as the length asks for.
pub fn hang(a: Vec3, b: Vec3, length: f32) -> [Vec3; LINKS + 1] {
    let way = a.distance(b);
    let spare = (length - way).max(0.0);
    let sag = (0.375 * way * spare).sqrt().max(spare * 0.5 * (1.0 - way / length.max(1e-4)).max(0.0));
    std::array::from_fn(|i| {
        let t = i as f32 / LINKS as f32;
        a.lerp(b, t) - Vec3::Y * sag * 4.0 * t * (1.0 - t)
    })
}

fn tube(points: &[Vec3], radius: f32) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let (mut at, mut out) = (Vec::with_capacity(points.len() * SIDES), Vec::with_capacity(points.len() * SIDES));
    for i in 0..points.len() {
        let along = (points[(i + 1).min(points.len() - 1)] - points[i.saturating_sub(1)]).normalize_or(Vec3::X);
        let u = along.any_orthonormal_vector();
        let v = along.cross(u);
        for k in 0..SIDES {
            let (s, c) = (k as f32 / SIDES as f32 * std::f32::consts::TAU).sin_cos();
            let n = u * c + v * s;
            at.push((points[i] + n * radius).to_array());
            out.push(n.to_array());
        }
    }
    (at, out)
}

fn blank() -> Mesh {
    let n = (LINKS + 1) * SIDES;
    let mut indices = Vec::with_capacity(LINKS * SIDES * 6);
    for i in 0..LINKS {
        for k in 0..SIDES {
            let (a, b) = ((i * SIDES + k) as u32, (i * SIDES + (k + 1) % SIDES) as u32);
            let s = SIDES as u32;
            indices.extend([a, b, b + s, a, b + s, a + s]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, (0..n).map(|i| [(i / SIDES) as f32 / LINKS as f32, (i % SIDES) as f32 / SIDES as f32]).collect::<Vec<_>>())
        .with_inserted_indices(Indices::U32(indices))
}

fn find_ends(mut ropes: Query<(&Rope, &mut Ends)>, names: Query<(Entity, &Name)>) {
    for (rope, mut ends) in &mut ropes {
        if ends.0.is_some() || rope.from.is_empty() || rope.to.is_empty() {
            continue;
        }
        let of = |name: &str| names.iter().find(|(_, n)| n.as_str() == name).map(|(e, _)| e);
        if let (Some(a), Some(b)) = (of(&rope.from), of(&rope.to)) {
            ends.0 = Some((a, b));
        }
    }
}

fn draw(mut commands: Commands, mut ropes: Query<(Entity, &Rope, &Ends, &GlobalTransform, &mut Visibility, Option<&Mesh3d>)>, places: Query<&GlobalTransform>, mut meshes: ResMut<Assets<Mesh>>) {
    for (e, rope, ends, own, mut seen, mesh) in &mut ropes {
        let tied = ends.0.and_then(|(a, b)| Some((places.get(a).ok()?.translation(), places.get(b).ok()?.translation())));
        let want = if tied.is_some() { Visibility::Inherited } else { Visibility::Hidden };
        if *seen != want {
            *seen = want;
        }
        let Some((a, b)) = tied else { continue };
        let Some(mesh) = mesh else {
            commands.entity(e).insert((Mesh3d(meshes.add(blank())), NoFrustumCulling));
            continue;
        };
        let back = own.affine().inverse();
        let points = hang(a, b, rope.length).map(|p| back.transform_point3(p));
        let Some(mut mesh) = meshes.get_mut(&mesh.0) else { continue };
        let (at, out) = tube(&points, rope.radius);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, at);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, out);
    }
}

/// The `rope` module: what scripts can call.
pub struct Api;
#[gobo::module(name = "rope", ctx = HostCtx)]
impl Api {
    /// The rope hangs between `a` and `b` from now on, wherever they go.
    pub fn tie(ctx: &mut HostCtx, rope: EntityId, a: EntityId, b: EntityId) {
        if let Some(mut ends) = ctx.world().get_mut::<Ends>(Entity::from_bits(rope.0)) {
            ends.0 = Some((Entity::from_bits(a.0), Entity::from_bits(b.0)));
        }
    }
    /// It is tied to nothing, and not drawn.
    pub fn untie(ctx: &mut HostCtx, rope: EntityId) {
        let world = ctx.world();
        let e = Entity::from_bits(rope.0);
        if let Some(mut ends) = world.get_mut::<Ends>(e) {
            ends.0 = None;
        }
        if let Some(mut r) = world.get_mut::<Rope>(e) {
            r.from.clear();
            r.to.clear();
        }
    }
    /// How long it is, in metres: longer than the way between its ends, it sags.
    pub fn set_length(ctx: &mut HostCtx, rope: EntityId, metres: f64) {
        if let Some(mut r) = ctx.world().get_mut::<Rope>(Entity::from_bits(rope.0)) {
            r.length = metres.max(0.0) as f32;
        }
    }
    /// Are its ends as far apart as it is long?
    pub fn is_tight(ctx: &mut HostCtx, rope: EntityId) -> bool {
        let world = ctx.world();
        let e = Entity::from_bits(rope.0);
        let Some(length) = world.get::<Rope>(e).map(|r| r.length) else { return false };
        let Some((a, b)) = world.get::<Ends>(e).and_then(|e| e.0) else { return false };
        let at = |e| world.get::<GlobalTransform>(e).map(|g| g.translation());
        matches!((at(a), at(b)), (Some(a), Some(b)) if a.distance(b) >= length)
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.rope: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        app.register_type::<Rope>().add_systems(Update, find_ends.after(ScriptSet::Update));
        // a headless app (tests, tools) has no meshes: nothing is drawn
        if app.world().contains_resource::<Assets<Mesh>>() {
            app.add_systems(PostUpdate, draw.after(TransformSystems::Propagate));
        }
    }
}

/// The text of `scripts/host.goboi`: the interface of `rope` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.rope (made by `cargo test` in crate/): the rope module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_sags_by_its_length_and_goes_straight_when_tight() {
        let (a, b) = (Vec3::ZERO, Vec3::new(8.0, 0.0, 0.0));
        let long = |p: &[Vec3]| p.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>();
        assert!(hang(a, b, 6.0).iter().all(|p| p.y == 0.0));
        let p = hang(a, b, 9.0);
        assert!(p[LINKS / 2].y < -1.0 && (long(&p) - 9.0).abs() < 0.3, "{} long", long(&p));
        assert_eq!((p[0], p[LINKS]), (a, b));
        // both ends in one hand: it hangs down half its length
        assert!((hang(a, a, 4.0)[LINKS / 2].y + 2.0).abs() < 0.01);
    }
}
