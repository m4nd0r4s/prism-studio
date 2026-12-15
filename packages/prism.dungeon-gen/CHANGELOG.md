# Changelog

## 1.3.0

* A dungeon written as a prefab is now `prefabs/<name>.prefab.ron` (the Studio's prefab asset type, one root entity), not a `.scene.ron` with role Prefab. A level is still `levels/<name>.scene.ron`.

## 1.2.0

* **The Prototype grid look is back** (a sixth look). The package ships its own shader and materials (`dungeon_grid.wesl`, `grid.mat.ron` and a floor, a wall and a pillar variant). The Studio copies them into the project, in `assets/packages/prism_dungeon_gen/materials/`, when the package is installed, so the shader path is the project's own and it loads. The blocks of this look carry a `DynamicMaterial3d` that names those files. The five colour looks are unchanged.
* The materials are yours to edit; an update keeps a file you changed, and removing the package removes the ones you did not change. A dungeon you made with this look keeps working while the files are in the project.

## 1.1.0

* **A panel** (*Tools > Dungeon…*): seed with *Next* and *Random*, width, depth, splits, smallest
  room, pillars, tile merging, a look (Stone, Moss, Sand, Ember, Ice), the output and the name,
  and a one-line summary. The form of *Generate dungeon* in the palette has the same numbers.
* **A live preview** over the viewport while the panel is open: the floor in cyan, the walls dim,
  the first room (where *Start* goes) in orange. It follows every slider.
* **Scene or prefab.** *Output* writes `levels/<name>.scene.ron` (a level) or
  `prefabs/<name>.scene.ron` (role Prefab, to instance in other scenes). A name with a folder
  (`scenes/d1`) is used as it is. A file that exists is never overwritten: the next one is
  `<name>_2`.
* **No other package.** The blocks are plain-colour meshes (`PrimitiveMesh`, a StandardMaterial)
  instead of the prototype grid prefabs, because Prism cannot load a shader that lives in a
  package (bead prism-studio-x42). The dependency on `prism.prototype-materials` is gone.
* *Merge tiles into strips* (on by default) makes one block per run of cells: about 5x fewer
  entities, a scene that opens and draws faster.
* Everything under a `Dungeon` root entity.

## 1.0.0

* Generate dungeon: BSP rooms and corridors, a form, one project undo step.
