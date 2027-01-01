# Physics (Rapier)

Rigid bodies, colliders, sensors, joints and a character controller for the game, as reflected components you
add in the Studio, and a `rapier::` API for Gobo: raycasts, shape casts, overlaps, sensor events, forces,
`move_and_slide`. It wraps [`bevy_rapier3d`](https://crates.io/crates/bevy_rapier3d) 0.37 (Bevy 0.20, Rapier
0.36): no fork, no patch.

A **runtime** package (Rust that runs in the game) and an **editor-tool** (collider shapes in the viewport, "Fit
collider to mesh", a layers editor, a debug-draw switch for Play).

```sh
prism pkg install prism.physics-rapier --yes        # then rebuild; main.rs adds PrismPackagesPlugin once
```

## Choosing a physics backend

Prism has no common physics interface (decision 2026-12-14): each backend is its own package with its own
idiomatic Gobo API, and you install the one you want.

| | `prism.physics-rapier` (this) | `prism.physics-avian` (later) |
|---|---|---|
| Engine | Rapier through `bevy_rapier3d` | Avian |
| Gobo module | `rapier::` | `avian::` |
| Status | 1.0 | not started |
| Pick it for | a character controller, scene queries (a beam solver casts 14 rays in 40 µs), CCD, stable stacking | an ECS-native engine that fits Bevy's change detection and rollback |

Switching later is a rewrite of the physics calls in scripts and of the components in scenes, not a flag:
the two packages do not share a component. If you only need rays and overlaps (a lit-zone query, a beam),
Rapier is the lighter way in: static colliders and `raycast` need no body that moves.

## Components

They show in Add Component under **Physics (Rapier)** and in Properties. A body or collider in a scene is data:
the package syncs it to Rapier in `PostUpdate`, before the step. (Bevy Rapier registers types called
`RigidBody`, `Velocity` and so on, and a scene file names a type by its short name; so the ones that would clash
have a `Rapier` prefix.)

| Component | What it is |
|---|---|
| `RapierBody` | `kind`: `Dynamic`, `Kinematic` (moved by its `Transform`) or `Fixed`; `gravity_scale`, damping, `lock_rotation`, `can_sleep` |
| `Collider` | `shape` (`Cuboid`, `Ball`, `Capsule`, `Cylinder`, `Cone`, `ConvexMesh`, `TriMesh`), `offset`, `sensor`, `density`, `tag`, `events` |
| `RapierFriction`, `RapierRestitution` | coefficient and how it combines |
| `RapierVelocity` | the velocity a body starts with |
| `RapierGroups` | `member_of` and `collides_with`, lists of layer names |
| `RapierCcd` | continuous collision detection for fast things |
| `Joint` | `Fixed`, `Revolute` or `Prismatic` to another entity, with anchors, axis and limits |
| `KinematicCharacterController` | what `move_and_slide` reads: slope, step height, snap to the ground, push |

`ConvexMesh` and `TriMesh` are built from the entity's own mesh when the game starts (a convex hull for things
that move, the triangles for static level geometry).

A collider with `sensor: true` reports what enters it and stays out of the way. A sensor sees solid colliders;
a kinematic body that moves by its `Transform` is enough to carry one (Volley's shots).

## Layers

A `*.layers.ron` file in the assets names the collision layers (at most 32) and, if you want, what collides:

```ron
Layers(
    layers: ["Player", "Enemy", "PlayerShot", "EnemyShot"],
    matrix: [("PlayerShot", "Enemy"), ("EnemyShot", "Player")],
)
```

* The names are the Gobo enum `rapier::Layer` (generated: the game writes it into `scripts/host.goboi`, and the
  layers editor does as you edit, so completion knows a new layer at once).
* Another package may have a `Layer` too (`prism.motion`), and the game's types share one namespace: add
  `type_name: "CollisionLayer"` to the file and scripts write `use rapier::CollisionLayer`.
* `RapierGroups { member_of: ["PlayerShot"] }` puts a collider on layers. Its `collides_with` lists the layers it
  meets; when it is empty and the file has a matrix, it meets the layers the matrix pairs with its own; without
  a matrix, everything.
* Open the file (double-click in the Assets browser) for the editor: pick a layer, tick the layers it collides
  with, add or remove a layer. Every change writes the file and the enum.

## The `rapier::` API

Everything is a host call that returns plain data; `///` docs show on hover. `Filter { groups, exclude,
sensors, solid }` takes the layers a query sees (empty: all), an entity to skip, whether sensors stop it, and
whether a ray that starts inside a collider hits it at distance 0.

```gobo
use rapier::{Filter, Layer}

let hit = rapier::raycast(origin, dir, 20.0, Filter { groups: [Layer::Optic] })
if let Some(h) = hit {
    // h.entity, h.point, h.normal (faces the ray), h.dist, h.front, h.tag (the collider's tag)
}
```

| Function | |
|---|---|
| `raycast(origin, dir, max_dist, filter) -> Hit?` | the nearest collider the ray meets |
| `raycast_all(origin, dir, max_dist, filter, limit) -> [Hit]` | every collider along the ray, nearest first |
| `shapecast(shape, origin, dir, max_dist, filter) -> Hit?` | sweeps a `Shape` (`Ball(r)`, `Cuboid(half)`, `Capsule(half_height, r)`); `dist` is how far it travelled |
| `overlap(shape, at, filter) -> [Entity]` | the entities whose colliders touch the shape |
| `sensed(sensor) -> [Entity]` | what is inside a sensor now |
| `velocity(e)`, `set_velocity(e, v)`, `set_angular_velocity(e, w)` | velocities |
| `apply_impulse(e, i)`, `apply_torque_impulse(e, i)`, `set_force(e, f)` | pushes (`set_force` keeps pushing until you set another) |
| `move_and_slide(e, desired, dt) -> Move` | a character: slides along what it meets; `Move { moved, grounded, hit }` |
| `gravity()`, `set_gravity(g)` | the world's gravity |
| `set_timestep(dt)` | a fixed step per frame (`0.0`: the frame time) |
| `set_active(on)` | freeze or run the simulation; queries and events still work frozen |
| `debug_draw(on)`, `debug_draw_on()` | Rapier's debug lines over the game |

**Events** are delivered to the entity they are about, as Gobo events (`@on(event)`, the argument says which):

```gobo
@behaviour(requires: [Bullet])
struct Shot {}

impl Shot {
    @on(event)
    fn entered(var self, e: EnterSensor, me: Entity) {
        // e.other is the enemy this shot went into
        me.despawn()
    }
}
```

| Event | Sent to | When |
|---|---|---|
| `EnterSensor { other }`, `ExitSensor { other }` | the sensor | something enters or leaves it |
| `CollisionStarted { other }`, `CollisionEnded { other }` | both entities | two solid colliders touch or part |

Events arrive from the physics step, so a game script sees them one frame after the touch. (`@on(enter_sensor)`
as a hook of its own needs a Gobo hook kind; the event form is what Gobo has today.)

## In the Studio

* **Collider shapes** are drawn over the viewport for every entity whose scene file lists a `Collider`: a
  wireframe per shape, green for solids, orange for sensors, lighter when selected. Menu `Physics`, or the
  Physics panel, shows or hides them. (An entity that gets its collider from a prefab shows none yet.)
* **Fit collider to mesh** (menu `Physics`, command palette, Physics panel) gives each selected entity a
  collider the size of its `ShapeMesh`, or a convex hull of its mesh when the mesh is not a primitive. One undo
  step.
* **Layers editor** as above.
* **Debug draw in Play** switches Rapier's debug lines on in the running game (Physics panel or menu).
  `PRISM_RAPIER_DEBUG=1` starts a game with them on.

## Cost

Measured in release, Apple M4 Pro, on the real games:

| | MeshRayCast | `rapier::raycast` |
|---|---|---|
| Halflight room 1, 5 casts a frame | 9.6 µs a cast, 0.066 ms for the solve | 2.3 µs, 0.029 ms |
| Halflight stress room, 14 casts | 6.5 µs, 0.109 ms | 0.8 µs, 0.038 ms |

The host call itself (reading the arguments, the query, building the `Hit`) is about 0.5 µs with a few dozen
colliders.

## Limits

* 3D only; a 2D package is a separate one.
* `move_and_slide` moves the `Transform`; the character is the kinematic body Rapier sees next step.
* Joints are components; there is no Gobo call that makes one.
* `shapecast` and `overlap` take a shape without a rotation.
