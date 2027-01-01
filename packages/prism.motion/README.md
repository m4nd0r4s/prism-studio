# prism.motion

Recorded motion on any humanoid. A body is given by its joints, so one library of clips fits a child, a giant or a goblin.

- **Walking that follows the speed**: stand, walk, jog and sprint melt into each other, always on the same foot, without sliding.
- **Actions on top**: a strike, a spell, a roll. `Layer::UpperBody` leaves the legs walking; `Layer::Full` takes the whole body.
- **A face that looks** at someone, as far as a neck turns.
- **Marks**: the moment a strike lands or a foot comes down reaches the script as an event.

```gobo
use motion
use motion::{Clip, Layer, Mark, MotionMark}

@on(update)
fn strike(var self, dt: float) {
    if input::just_pressed(Action::Attack) {
        motion::play(self.entity, Clip::SwordAttack, Layer::UpperBody, 1.0)
    }
}

@on(event)
fn struck(var self, event: MotionMark) {
    if event.mark == Mark::Hit { hurt_who_is_ahead() }
}
```

| `motion::` | |
|---|---|
| `move_at(body, speed)` | the speed over the ground; it does not move the entity |
| `idle(body, clip)` | what the body does when it neither walks nor acts |
| `play(body, clip, layer, speed)` | an action, once |
| `hold(body, clip, layer, speed)` | the same, but the last pose stays (a fall, a block) |
| `stop(body)`, `is_acting(body)` | |
| `look_at(body, target)`, `look_ahead(body)` | |
| `tell_steps(body, on)` | also sends `StepLeft` and `StepRight` |
| `length(clip)` | seconds |

## From a scene

```ron
( id: "body", name: "Body", components: { "Transform": "()", "Humanoid": "( idle: \"Idle\" )" } ),
( id: "coat", name: "Coat", parent: "body", components: { "Transform": "()", "Mesh3d": "models/coat.glb#Mesh0/Primitive0", "HumanoidSkin": "()" } ),
( id: "lantern", name: "Lantern", parent: "body", components: { "BoneSocket": "( bone: \"handR\", offset: (0.0, -0.1, 0.0), upright: true )" } ),
```

The meshes are skinned (`JOINTS_0`, `WEIGHTS_0`) to the 29 names of `bone::NAMES`, in that order; the body faces +Z. `joints` gives its own proportions.

`grip(body, left, right)` / `let_go(body)` put the wrists on two entities that may move; `look(body, yaw, pitch)` turns the face.

## From Rust

Give the entity a mesh skinned to `prism_motion::bone::NAMES` in its rest pose, and a `Motion::new(Arc::new(Rig::new(joints, holds, library())))`.
The package adds the bones and places them in `MotionSet` (`PostUpdate`).

## Animals and the rest

`ChildBones(names: ["body", "head", ..])` skins a mesh to named entities under it. Their `Transform` in the scene is the rest; a script moves them.

## The clips

66 clips of the [Universal Animation Library 1](https://opengameart.org/content/universal-animation-library) and
[2](https://opengameart.org/content/universal-animation-library-2) by Quaternius (CC0). `tools/export_motions.js` turns the `.glb` files into
`crate/library/motions.bin` and finds the marks.

## Not yet

Your own clips from a `.glb` in the Studio, a preview, marks on a timeline, and recorded clips for animals with four legs.
