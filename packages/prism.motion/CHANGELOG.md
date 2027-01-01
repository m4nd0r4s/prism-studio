# Changelog

## Unreleased

- `Humanoid`, `HumanoidSkin` and `BoneSocket`: a body from a scene without Rust, in as many meshes as it has materials, with things on its bones (a lantern that hangs upright).
- `motion::grip` and `motion::let_go`: the hands hold on to entities that move (a ship's wheel). `motion::look`: the face turns by angles.
- A body may hang from something that moves (a boat): it is posed from this frame's transforms.
- `Motion.steps` also tells `StepLeft` and `StepRight` for a gait that plays as the idle clip (a crowd's walkers have no speed), so every walking body puts its feet down.
- `Humanoid.phase` and `rate`: where in its clip a body at rest begins and how fast it goes, so a crowd does not breathe as one (or does).
- `Hold::Staff`: upright while its owner walks, swung by the hand in the clips that strike.
- An `UpperBody` action of a body that sits or kneels no longer stands it up.

## 1.0.0

- The first version: walking by speed, actions with layers, marks, looking, and 66 CC0 clips.
- `ChildBones`: a mesh follows bones that are entities of the same prefab, for bodies that a script moves by hand.
