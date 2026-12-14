# Dungeon generator

**Generate: Generate dungeon** in the command palette opens a form (seed, size, how many splits,
the smallest room, pillars, the scene's name) and writes a new scene: rooms and corridors from a
binary space partition, as floor tiles, wall blocks and pillars. The same seed gives the same
dungeon. The scene is one step of the project history: undo takes the file away.

It builds with the prefabs of `prism.prototype-materials` (>= 1.1): `floor`, `wall` and `pillar`,
so every tile is an instance you can open, restyle or replace in one place.

Permissions: none. It writes inside the project, through the document manager's file operations.

How it works (the source is `editor/main.gobo`, about 200 lines): split the map in halves `splits`
times along its longer side, put a room in each part, join the rooms one after the other with
L-shaped corridors, then put a wall block on every cell that touches a floor cell.
