# Changelog

## 1.3.0

* The three prefabs are now `prefabs/floor.prefab.ron`, `wall.prefab.ron` and `pillar.prefab.ron` (the Studio's prefab asset type). Update the package in a project to get them; the project's own references to the old `.scene.ron` names need to follow (the Studio's move tools do that).

## 1.2.0

* The assets are **copied into the project** on install, in `assets/packages/prism_prototype_materials/` (Prism never sees a `pkg://` path). They are yours to edit: an update keeps a file you changed, and removing the package removes the ones you did not. The materials and prefabs name each other by those project paths. This is what makes the grid shader load.

## 1.1.0

* Three prefabs on the grid materials: `prefabs/floor.scene.ron`, `wall.scene.ron` and `pillar.scene.ron`, the set the dungeon generator (`prism.dungeon-gen`) builds with.

## 1.0.0

- The grid shader and its six variants.
