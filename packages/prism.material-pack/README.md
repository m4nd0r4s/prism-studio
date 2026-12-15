# Material pack

Twelve ready materials for the Assets browser, each with a thumbnail:

| Material | Look | Shader |
|---|---|---|
| `gold`, `copper`, `steel`, `chrome` | polished metals | `pack_pbr` |
| `plastic_red`, `rubber`, `ceramic` | dielectrics, from glossy to matte | `pack_pbr` |
| `neon_cyan` | an emissive cyan (the material glows; add Bloom to the camera for the halo) | `pack_pbr` |
| `slate`, `sandstone`, `concrete`, `wood` | a procedural grain in world space (two colours, scale, stretch, contrast) | `pack_stone` |

```sh
prism pkg install prism.material-pack --yes
```

Pick a material in the Assets browser (**Packages > prism.material-pack > materials**, the folder
`packages/prism_material_pack/materials/`) and drop it on a mesh, or set `material` on a `PrimitiveMesh` /
`ModelMesh`.

## The files are in your project

Installing copies the package's files into `assets/packages/prism_material_pack/`, like every package's assets,
so the shader path (`packages/prism_material_pack/materials/pack_pbr.wesl`) is the project's own and works.

* **They are yours.** Edit a variant, add one (`parent: "packages/prism_material_pack/materials/pack_pbr.mat.ron"`
  plus `params`), change a shader. Nothing in the package is read at run time.
* **Update and remove are careful.** A file you did not change is updated or removed with the package; a file you
  changed stays, and the Studio says so. A file you deleted does not come back. Install, update and remove are
  each **one undo step** (Edit > Undo project).
* **No other package is needed.** The materials use the Prism standard surface, so nothing else has to be
  installed.

## The parameters

`pack_pbr` (`base` of the first eight): `base_color`, `metallic`, `roughness`, `reflectance`, `emissive`,
`emissive_strength`.

`pack_stone` (the grain materials): `color_a`, `color_b` (the two tones), `scale` (features per world unit),
`stretch` (1 round, more for streaks, as in wood), `contrast`, `roughness`, `metallic`.
