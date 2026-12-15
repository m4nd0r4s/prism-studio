# Prototype materials

A grid you can put on any mesh while you block a level out. The pattern is computed from the
**world position**, so a wall keeps one grid across its meshes and the cells stay one size
whatever the scale of the mesh is: 1 cell = 1 world unit by default.

| Material | Use |
|----------|-----|
| `materials/grid_dark.mat.ron` | floors, the neutral default |
| `materials/grid_light.mat.ron` | walls, ceilings |
| `materials/grid_orange.mat.ron` | things to interact with |
| `materials/grid_green.mat.ron` | goals, safe ground |
| `materials/grid_blue.mat.ron` | water, volumes |
| `materials/grid_red.mat.ron` | danger |

Installing the package copies its files into your project, in
`assets/packages/prism_prototype_materials/` (the Assets browser lists them under **Packages**).
Reference one from a scene or a material field as
`packages/prism_prototype_materials/materials/grid_dark.mat.ron`. The files are yours: edit a
colour in place. An update leaves a file you changed as it is, and removing the package removes the
files you did not change (and says which it kept).

`grid.mat.ron` is the base all six inherit from (`params`: `color_a`, `color_b`, `line_color`,
`cell`, `line_width`, `checker`).
