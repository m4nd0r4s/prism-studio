# Dungeon generator

Rooms and corridors from a seed, written as a level scene or as a prefab.

## Use

* **Tools > Dungeon…** (or the palette, *Dungeon…*) opens the panel and the preview. Move the
  sliders: the viewport shows the floor (cyan strips), the walls (dim strips) and the first room
  in orange, where the *Start* marker will be. **Generate** writes the file.
* **Generate dungeon** in the command palette opens the same numbers as a form, for a quick one.

| Setting | What it does |
|---|---|
| Seed | the same seed always gives the same dungeon. *Next* adds one, *Random* picks one |
| Width, Depth | the size of the map in cells (1 cell = 1 world unit) |
| Splits | how many times the map is cut in two: more splits, more and smaller rooms |
| Smallest room | the least width or depth of a room, in cells |
| Pillars | four pillars in each room that is 8 x 8 or bigger |
| Merge tiles into strips | one block per run of cells (about 5x fewer entities); off: one block per cell, easier to edit one by one |
| Look | Stone, Moss, Sand, Ember or Ice: the colours of floor, wall and pillar |
| Output | **Scene**: a level in `levels/`. **Prefab**: `prefabs/`, with the role Prefab, to instance in other scenes |
| Name | the file name (a name with a folder, `scenes/d1`, is used as it is) |

A generation is **one undo step** of the project (*Edit > Undo project*, the History panel): the
file goes away. A name that exists is never overwritten; the next dungeon is `<name>_2`.

The scene has one `Dungeon` entity with the groups `Floor`, `Walls` and `Pillars` under it, and
`Start` and `Exit` markers in the first and the last room (the rooms are joined in a chain).

## Looks and materials

Five looks are **plain colours**: every block is a `PrimitiveMesh` with a colour (a lit StandardMaterial,
no shader, no material file). They draw everywhere, whatever the project has.

The sixth, **Prototype grid**, is a world-space checker with lines (floor light, walls dark, pillars orange),
made by this package's own shader. Installing the package **copies its assets into your project**, in
`assets/packages/prism_dungeon_gen/materials/` (`dungeon_grid.wesl`, `grid.mat.ron` and the variants
`grid_floor`, `grid_wall`, `grid_pillar`). The blocks of the dungeon name those project files, so the shader
loads like any of yours. Edit a colour there and every dungeon with this look follows. An update keeps a file you
changed; removing the package removes the ones you did not change.

For a textured look, give the blocks a material of your own afterwards (select the `Floor` group, set a
material), or install the material pack (`prism.material-pack`): its materials land in
`assets/packages/prism_material_pack/materials/`, ready to drop onto a mesh.

## Permissions

None. It writes inside the project.

## How it works

The source is `editor/main.gobo`: split the map in halves `splits` times along its longer side,
put a room in each part, join the rooms one after the other with L-shaped corridors, put a wall
block on every cell that touches a floor cell, then merge the cells along x into strips.
