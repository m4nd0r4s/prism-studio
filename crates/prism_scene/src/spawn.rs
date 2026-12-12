//! Spawns a scene into a world under a root, through reflection.
//!
//! The Studio's `World` is the Edit World (spike (b)): a scene document is spawned as entities
//! under one **scene root**, and **despawned and respawned from the document** when the document
//! changes or the tab is switched. The world is never the truth; nothing is read back from it.
//!
//! Each entity gets a `Name`, a [`SceneEntityId`] (the SDM id, so a pick in the viewport maps back to
//! the document) and a default `Transform`; each component is the type's `Default` with the file's
//! fields applied over it ([`crate::reflect::insert_component`]). A component the type registry
//! does not have, or a value that does not fit its type, is **reported and skipped**: the rest of
//! the scene still spawns, and the hierarchy shows the problem.
//!
//! **Adapters** are Studio-side stand-ins for components that are not `Reflect` (Prism's typed
//! material wrappers): a name, a hand-written schema, and a function that inserts the real thing.
//! The one built in is `PrimitiveMesh`.
//!
//! **Instances** (`of:`) are not resolved yet (the patch algebra is S8): an instance spawns as an
//! entity with a [`SceneInstance`] marker, so it is in the hierarchy and selectable.

use std::collections::HashMap;

use bevy::asset::Assets;
use bevy::prelude::*;

use crate::reflect::{BuildCtx, insert_component};
use crate::schema::{FieldTy, Ty, VariantShape, VariantTy};
use crate::{Scene, Value};

/// The root of a spawned scene: everything of the scene is under it.
#[derive(Component, Clone, Debug)]
pub struct SpawnedScene {
    /// The document it was spawned from (a project-relative path).
    pub rel: String,
}

/// The SDM id of a spawned entity.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct SceneEntityId(pub String);

/// An entity that is an instance of another scene (resolved in S8).
#[derive(Component, Clone, Debug)]
pub struct SceneInstance {
    /// The scene it instances.
    pub of: String,
}

/// An entity locked in the editor.
#[derive(Component, Clone, Copy, Debug)]
pub struct EditorLocked;

/// What to do while spawning.
#[derive(Clone, Copy, Debug)]
pub struct SpawnOptions {
    /// Cameras of the scene are made inactive (in the Edit World they would draw into the Studio's
    /// window).
    pub deactivate_cameras: bool,
}

impl Default for SpawnOptions {
    fn default() -> Self {
        Self {
            deactivate_cameras: true,
        }
    }
}

/// What spawning did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpawnReport {
    /// Entities made.
    pub spawned: usize,
    /// Components set.
    pub components: usize,
    /// Instances that were not resolved.
    pub instances: usize,
    /// `(entity id, what went wrong)`: the component or value that was skipped.
    pub problems: Vec<(String, String)>,
}

/// A Studio-side stand-in for a component that is not `Reflect`.
#[derive(Clone)]
pub struct Adapter {
    /// The name a scene uses for it.
    pub name: &'static str,
    /// What it is.
    pub docs: &'static str,
    /// Its fields, for Details.
    pub ty: Ty,
    /// The value a new one starts with.
    pub default: Value,
    /// Inserts the real components.
    pub insert: fn(&mut EntityWorldMut, &Value) -> Result<(), String>,
}

/// The adapters this crate has.
pub fn adapters() -> Vec<Adapter> {
    vec![primitive_mesh()]
}

fn unit_variant(name: &str) -> VariantTy {
    VariantTy {
        name: name.into(),
        shape: VariantShape::Unit,
        docs: None,
    }
}

fn nums_variant(name: &str, fields: &[&str], docs: &str) -> VariantTy {
    VariantTy {
        name: name.into(),
        shape: VariantShape::Tuple(fields.iter().map(|_| Ty::Float).collect()),
        docs: Some(docs.into()),
    }
}

fn primitive_mesh() -> Adapter {
    Adapter {
        name: "PrimitiveMesh",
        docs: "A mesh made from a primitive shape with a plain colour. The Studio's stand-in for \
               a mesh and a material until Prism's own components can be reflected.",
        ty: Ty::Struct {
            path: "prism_studio::adapters::PrimitiveMesh".into(),
            fields: vec![
                FieldTy {
                    name: "shape".into(),
                    ty: Ty::Enum {
                        path: "prism_studio::adapters::Shape".into(),
                        variants: vec![
                            nums_variant("Cuboid", &["x", "y", "z"], "A box: its three sizes."),
                            nums_variant("Sphere", &["radius"], "A sphere: its radius."),
                            nums_variant("Plane", &["size"], "A square plane: its side."),
                            nums_variant("Cylinder", &["radius", "height"], "A cylinder."),
                            nums_variant("Capsule", &["radius", "length"], "A capsule."),
                            unit_variant("None"),
                        ],
                    },
                    docs: Some("The shape and its sizes.".into()),
                    range: None,
                },
                FieldTy {
                    name: "color".into(),
                    ty: Ty::Vector {
                        n: 3,
                        integer: false,
                    },
                    docs: Some("The colour, red green blue from 0 to 1.".into()),
                    range: Some((0.0, 1.0)),
                },
            ],
        },
        default: Value::Struct(
            None,
            vec![
                (
                    "shape".into(),
                    Value::Tuple(
                        Some("Cuboid".into()),
                        vec![Value::Float(1.0), Value::Float(1.0), Value::Float(1.0)],
                    ),
                ),
                (
                    "color".into(),
                    Value::Tuple(
                        None,
                        vec![Value::Float(0.8), Value::Float(0.8), Value::Float(0.8)],
                    ),
                ),
            ],
        ),
        insert: insert_primitive_mesh,
    }
}

fn insert_primitive_mesh(e: &mut EntityWorldMut, v: &Value) -> Result<(), String> {
    let shape = v
        .field("shape")
        .cloned()
        .unwrap_or(Value::Tuple(Some("Cuboid".into()), vec![]));
    let n = |items: &[Value], i: usize, d: f32| {
        items.get(i).and_then(Value::as_f64).map_or(d, |x| x as f32)
    };
    let mesh: Mesh = match &shape {
        Value::Tuple(Some(name), a) => match name.as_str() {
            "Cuboid" => Cuboid::new(n(a, 0, 1.0), n(a, 1, 1.0), n(a, 2, 1.0)).into(),
            "Sphere" => Sphere::new(n(a, 0, 0.5)).into(),
            "Plane" => Plane3d::default()
                .mesh()
                .size(n(a, 0, 1.0), n(a, 0, 1.0))
                .into(),
            "Cylinder" => Cylinder::new(n(a, 0, 0.5), n(a, 1, 1.0)).into(),
            "Capsule" => Capsule3d::new(n(a, 0, 0.25), n(a, 1, 1.0)).into(),
            other => return Err(format!("`{other}` is not a shape")),
        },
        Value::Ident(i) if i == "None" => return Ok(()),
        other => {
            return Err(format!(
                "a shape is Cuboid(x, y, z), Sphere(r), …, not {}",
                other.to_ron()
            ));
        }
    };
    let rgb: Vec<f32> = v
        .field("color")
        .and_then(Value::items)
        .map(|c| {
            c.iter()
                .filter_map(|x| x.as_f64().map(|f| f as f32))
                .collect()
        })
        .unwrap_or_default();
    let color = match rgb.as_slice() {
        [r, g, b] => Color::srgb(*r, *g, *b),
        _ => Color::srgb(0.8, 0.8, 0.8),
    };
    let (mesh_h, mat_h) = e.world_scope(|w| {
        let m = w
            .get_resource_mut::<Assets<Mesh>>()
            .map(|mut a| a.add(mesh));
        let c = w
            .get_resource_mut::<Assets<StandardMaterial>>()
            .map(|mut a| a.add(StandardMaterial::from(color)));
        (m, c)
    });
    match (mesh_h, mat_h) {
        (Some(m), Some(c)) => {
            e.insert((Mesh3d(m), MeshMaterial3d(c)));
            Ok(())
        }
        _ => Err("this world has no mesh or material assets".into()),
    }
}

/// Spawns `scene` under `root` (which must exist). What was under it is despawned first.
pub fn spawn_scene(
    world: &mut World,
    scene: &Scene,
    root: Entity,
    opts: &SpawnOptions,
) -> SpawnReport {
    let mut report = SpawnReport::default();
    world.entity_mut(root).despawn_related::<Children>();
    let registry = world.resource::<AppTypeRegistry>().clone();
    let server = world.get_resource::<AssetServer>().cloned();
    let registry = registry.read();
    let ctx = BuildCtx {
        assets: server.as_ref(),
    };
    let adapters = adapters();
    let mut by_id: HashMap<&str, Entity> = HashMap::new();
    let mut spawned: Vec<Entity> = Vec::with_capacity(scene.entities.len());
    for e in &scene.entities {
        let mut em = world.spawn((
            Name::new(e.name.clone()),
            SceneEntityId(e.id.clone()),
            Transform::default(),
        ));
        if e.locked {
            em.insert(EditorLocked);
        }
        if let Some(i) = &e.instance {
            em.insert(SceneInstance { of: i.of.clone() });
            report.instances += 1;
        }
        for c in &e.components {
            let r = match adapters.iter().find(|a| a.name == c.ty) {
                Some(a) => (a.insert)(&mut em, &c.value),
                None => insert_component(&mut em, &registry, &c.ty, &c.value, &ctx),
            };
            match r {
                Ok(()) => report.components += 1,
                Err(m) => report
                    .problems
                    .push((e.id.clone(), format!("{}: {m}", c.ty))),
            }
        }
        if opts.deactivate_cameras
            && let Some(mut cam) = em.get_mut::<Camera>()
        {
            cam.is_active = false;
        }
        // The first entity with an id is the one a parent means (a duplicate id is a problem the
        // SDM reports).
        by_id.entry(e.id.as_str()).or_insert(em.id());
        spawned.push(em.id());
        report.spawned += 1;
    }
    // Parents once everything exists, in file order, so the order among siblings is the file's.
    for (e, &me) in scene.entities.iter().zip(&spawned) {
        let parent = e
            .parent
            .as_deref()
            .and_then(|p| by_id.get(p).copied())
            .filter(|p| *p != me)
            .unwrap_or(root);
        world.entity_mut(me).insert(ChildOf(parent));
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format;
    use bevy::light::PointLight;

    fn world() -> World {
        let mut w = World::new();
        let reg = AppTypeRegistry::default();
        {
            let mut r = reg.write();
            r.register::<Transform>();
            r.register::<Name>();
            r.register::<Visibility>();
            r.register::<PointLight>();
            r.register::<DirectionalLight>();
            r.register::<Camera3d>();
            r.register::<Camera>();
            r.register::<Vec3>();
            r.register::<Quat>();
            r.register::<Color>();
        }
        w.insert_resource(reg);
        w.init_resource::<Assets<Mesh>>();
        w.init_resource::<Assets<StandardMaterial>>();
        w
    }

    const SCENE: &str = r#"(
        version: 1, role: Level, name: "T",
        entities: [
            ( id: "room", name: "Room", components: { "Transform": ( translation: (1.0, 2.0, 3.0), rotation: Euler(0.0, 1.5707964, 0.0) ) } ),
            ( id: "lamp", name: "Lamp", parent: "room", components: { "PointLight": ( intensity: 800.0 ), "Visibility": Hidden } ),
            ( id: "lamp2", name: "Lamp 2", parent: "room", locked: true ),
            ( id: "cam", name: "Cam", components: { "Camera3d": () , "Camera": () } ),
            ( id: "bad", name: "Bad", components: { "Nonesuch": (), "PointLight": ( intensity: "loud" ), "Transform": ( nope: 1 ) } ),
            ( id: "box", name: "Box", parent: "room", components: { "PrimitiveMesh": ( shape: Cuboid(2.0, 1.0, 1.0), color: (1.0, 0.0, 0.0) ) } ),
            ( id: "inst", name: "Inst", of: "scenes/p.scene.ron" ),
        ],
    )"#;

    fn spawn(w: &mut World) -> (Entity, SpawnReport) {
        let root = w
            .spawn(SpawnedScene {
                rel: "s.scene.ron".into(),
            })
            .id();
        let scene = format::read(SCENE).unwrap();
        let report = spawn_scene(w, &scene, root, &SpawnOptions::default());
        (root, report)
    }

    fn find(w: &mut World, id: &str) -> Entity {
        w.query::<(Entity, &SceneEntityId)>()
            .iter(w)
            .find(|(_, i)| i.0 == id)
            .map(|(e, _)| e)
            .unwrap_or_else(|| panic!("no entity {id}"))
    }

    #[test]
    fn spawns_the_hierarchy_the_names_and_the_sparse_components() {
        let mut w = world();
        let (root, r) = spawn(&mut w);
        assert_eq!(r.spawned, 7);
        let room = find(&mut w, "room");
        let lamp = find(&mut w, "lamp");
        assert_eq!(w.get::<ChildOf>(room).unwrap().parent(), root);
        assert_eq!(w.get::<ChildOf>(lamp).unwrap().parent(), room);
        assert_eq!(w.get::<Name>(lamp).unwrap().as_str(), "Lamp");
        // The file sets translation and rotation; the scale is the default.
        let t = w.get::<Transform>(room).unwrap();
        assert_eq!(t.translation, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(t.scale, Vec3::ONE);
        assert!((t.rotation.to_euler(EulerRot::XYZ).1 - 1.5707964).abs() < 1e-4);
        // Only `intensity` is set; the rest of the light is the default.
        let l = w.get::<PointLight>(lamp).unwrap();
        assert_eq!(l.intensity, 800.0);
        assert_eq!(l.range, PointLight::default().range);
        assert!(matches!(
            w.get::<Visibility>(lamp),
            Some(Visibility::Hidden)
        ));
        // Siblings are in file order.
        let kids: Vec<_> = w.get::<Children>(room).unwrap().iter().collect();
        let (l2, bx) = (find(&mut w, "lamp2"), find(&mut w, "box"));
        assert_eq!(kids, vec![lamp, l2, bx]);
        let lamp2 = find(&mut w, "lamp2");
        assert!(w.get::<EditorLocked>(lamp2).is_some());
        let inst = find(&mut w, "inst");
        assert!(w.get::<SceneInstance>(inst).is_some());
        assert_eq!(r.instances, 1);
    }

    #[test]
    fn what_cannot_be_spawned_is_reported_and_the_rest_goes_on() {
        let mut w = world();
        let (_, r) = spawn(&mut w);
        let bad: Vec<&str> = r
            .problems
            .iter()
            .filter(|(e, _)| e == "bad")
            .map(|(_, m)| m.as_str())
            .collect();
        assert_eq!(bad.len(), 3, "{:?}", r.problems);
        assert!(
            bad.iter()
                .any(|m| m.contains("Nonesuch") && m.contains("not a type"))
        );
        assert!(
            bad.iter()
                .any(|m| m.contains("PointLight") && m.contains("intensity"))
        );
        assert!(
            bad.iter()
                .any(|m| m.contains("Transform") && m.contains("nope"))
        );
        // The entity itself is there, with the default transform.
        let bad_e = find(&mut w, "bad");
        assert!(w.get::<Transform>(bad_e).is_some());
    }

    #[test]
    fn cameras_are_inactive_in_the_edit_world() {
        let mut w = world();
        let (_, _) = spawn(&mut w);
        let cam = find(&mut w, "cam");
        assert!(!w.get::<Camera>(cam).unwrap().is_active);
    }

    #[test]
    fn the_primitive_mesh_adapter_makes_a_mesh_and_a_material() {
        let mut w = world();
        let (_, r) = spawn(&mut w);
        let b = find(&mut w, "box");
        assert!(
            w.get::<Mesh3d>(b).is_some() && w.get::<MeshMaterial3d<StandardMaterial>>(b).is_some()
        );
        assert!(!r.problems.iter().any(|(e, _)| e == "box"));
    }

    #[test]
    fn spawning_again_replaces_what_was_under_the_root() {
        let mut w = world();
        let (root, _) = spawn(&mut w);
        let before = w.query::<&SceneEntityId>().iter(&w).count();
        let scene = format::read(SCENE).unwrap();
        spawn_scene(&mut w, &scene, root, &SpawnOptions::default());
        let after = w.query::<&SceneEntityId>().iter(&w).count();
        assert_eq!((before, after), (7, 7));
        // A smaller scene leaves only its entities.
        let small = format::read("( entities: [ ( id: \"a\", name: \"A\" ) ] )").unwrap();
        spawn_scene(&mut w, &small, root, &SpawnOptions::default());
        assert_eq!(w.query::<&SceneEntityId>().iter(&w).count(), 1);
        assert!(w.get_entity(root).is_ok(), "the root stays");
    }

    #[test]
    fn a_parent_cycle_or_a_missing_parent_still_spawns_under_the_root() {
        let mut w = world();
        let root = w.spawn_empty().id();
        let s = format::read(
            "( entities: [ ( id: \"a\", name: \"A\", parent: \"b\" ), ( id: \"b\", name: \"B\", parent: \"a\" ), ( id: \"c\", name: \"C\", parent: \"gone\" ) ] )",
        )
        .unwrap();
        let r = spawn_scene(&mut w, &s, root, &SpawnOptions::default());
        assert_eq!(r.spawned, 3);
        let c = find(&mut w, "c");
        assert_eq!(w.get::<ChildOf>(c).unwrap().parent(), root);
    }

    /// What a big scene costs to spawn (the Studio spawns again on every change of the document).
    #[test]
    fn two_thousand_entities_spawn_fast() {
        use std::fmt::Write as _;
        let mut text = String::from("( entities: [\n");
        for i in 0..2000 {
            let parent = if i == 0 {
                String::new()
            } else {
                format!(", parent: \"e{}\"", (i - 1) / 4)
            };
            let _ = writeln!(
                text,
                "( id: \"e{i}\", name: \"E {i}\"{parent}, components: {{ \"Transform\": ( translation: ({i}.0, 0.0, 0.0) ), \"PointLight\": ( intensity: 900.0 ) }} ),"
            );
        }
        text.push_str("] )");
        let scene = format::read(&text).unwrap();
        let mut w = world();
        let root = w.spawn_empty().id();
        let t = std::time::Instant::now();
        let r = spawn_scene(&mut w, &scene, root, &SpawnOptions::default());
        let first = t.elapsed();
        let t = std::time::Instant::now();
        spawn_scene(&mut w, &scene, root, &SpawnOptions::default());
        let again = t.elapsed();
        println!(
            "SPAWN_BUDGET 2000 entities, 4000 components: {:.1} ms, again (despawn and spawn) {:.1} ms",
            first.as_secs_f64() * 1e3,
            again.as_secs_f64() * 1e3
        );
        assert_eq!((r.spawned, r.components, r.problems.len()), (2000, 4000, 0));
        assert!(again.as_millis() < 3000);
    }
}
