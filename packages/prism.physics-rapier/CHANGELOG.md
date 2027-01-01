# Changelog

## Unreleased

- `type_name: "CollisionLayer"` in the layers file names the enum, for a game that also uses a package with a `Layer` of its own (`prism.motion`).
- A project with no `*.layers.ron` gets no `rapier::Layer` enum (and `Filter.groups` stays empty), so it can use `prism.motion`, which has a `Layer` too.
- The collider overlay draws the colliders an **instance** gets from its prefab (`.prefab.ron`), and works while a prefab is open. The instance's rotation and scale are not applied; a variant's base is not followed.

## 1.0.0

- Reflected components `RapierBody`, `Collider`, `RapierFriction`, `RapierRestitution`, `RapierVelocity`,
  `RapierGroups`, `RapierCcd`, `Joint`, `KinematicCharacterController` (Add Component > Physics (Rapier)).
- The `rapier::` Gobo API: `raycast`, `raycast_all`, `shapecast`, `overlap`, `sensed`, velocities, impulses,
  forces, `move_and_slide`, gravity, timestep, `set_active`, `debug_draw`; the events `EnterSensor`,
  `ExitSensor`, `CollisionStarted`, `CollisionEnded`.
- Collision layers: `*.layers.ron` (names and an optional matrix) generates `rapier::Layer`.
- Studio: collider shapes over the viewport, Fit collider to mesh, a layers editor, a debug-draw switch for Play.
- On `bevy_rapier3d` 0.37 (Bevy 0.20).
- The layers file is also found in an exported game: `assets/` next to the executable, or `Contents/Resources/assets` of a macOS `.app`.
