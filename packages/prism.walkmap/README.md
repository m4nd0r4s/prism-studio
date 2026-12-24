# prism.walkmap

The ground a game's people walk on. Generic: it knows turned rectangles on the ground and a graph of streets, not houses or a city.

## What it gives

- **Obstacles** (`Obstacles`, `Blocker`): a body is a circle that slides along whatever it meets and never goes through (`walk`), the closest free spot (`nearest_free`), `put`, `remove` and `clear_circle`.
- **Obstacles from the scene's objects** (`WalkBlock`): give an entity the component and its footprint (`width` by `depth`, scaled and turned as the entity is) is solid from the frame it comes to the world; it moves with the entity and goes when the entity is despawned or loses the component. A house, a stall, a gate, the cart of a peddler.
- **Routes** (`Streets`, `WalkMap::route`): the shortest way through the streets (A*), with both ends moved out of anything solid (a post put against a wall is still a place somebody can reach), and straight when there are no streets near.

## In a game

The game owns a `WalkMap` (`obstacles` + `streets`): a resource of its own, or a field of its city. The package finds it through `WalkAccess`, a function pointer: with a resource of the name `WalkMap` nothing needs to be done; a game that keeps it elsewhere does `app.insert_resource(WalkAccess(|world| &mut world.resource_mut::<City>().into_inner().walk))`.

With `default-features = false` the crate is the rules only: no engine, nothing but `std` (a game's `rules` crate takes it that way, so a server can run the same walking).

## Gobo module `walk`

`free`, `nearest`, `step` (slide), `route_length`, `route_points`, `block`, `unblock`, `clear`, `blocks`, `scene_blocks`, `corners`. See `scripts/host.goboi`.

## Studio

`PRISM_STUDIO_CHECK_ONLY=walkmap` is its scripted check (the same rules on a small city written into the fixture project).

Tests: `cargo test -p prism_walkmap` (the rules; the interface file is checked too).
