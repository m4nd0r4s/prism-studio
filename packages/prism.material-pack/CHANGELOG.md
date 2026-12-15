# Changelog

## 1.1.0

- The materials moved to `assets/packages/prism_material_pack/materials/` (they were in `materials/prism_pack/`), the same place every package's assets go. The package uses plain `[contents] assets` now; the manifest key `project` is gone from it. Scenes that named `materials/prism_pack/…` need the new path.

## 1.0.0

- Twelve materials in `materials/prism_pack/`: `gold`, `copper`, `steel`, `chrome`, `plastic_red`, `rubber`,
  `ceramic`, `neon_cyan` (plain PBR, the shader `pack_pbr`) and `slate`, `sandstone`, `concrete`, `wood`
  (a procedural grain in world space, the shader `pack_stone`).
- The files are copied **into the project** on install (a package's `[contents] project`): they are your files, the
  shader path is the project's own, and the Assets browser shows a lit thumbnail for each one.
- Removing the package takes away the files that are still as installed; a file you edited stays, with a note.
