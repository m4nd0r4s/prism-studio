# Watercolour

The look of Halflight's H0 spike, as content.

**Surface** (works as it is): `materials/watercolour.mat.ron` is a lit, fully rough painted
surface (pigment wash, granulation, pigment pooling at the border of a face); `wall`, `floor` and
`pedestal` are variants. Reference them as `packages/prism_watercolour/materials/wall.mat.ron` (the package copies its files into `assets/packages/prism_watercolour/` on install).

**Post** (shaders only): `post/painterly.wesl` (wobble, Kuwahara, colour bleed, luminous bypass),
`post/edges.wesl` (painted edges from depth and normals) and `post/paper.wesl` (grain, tint,
vignette). A post pass is *registered in Rust* with `#[post(shader = "…")]`, and Prism does not
load a post shader from a package yet, so these ship as source: register them (the copies are in `assets/packages/prism_watercolour/post/`) the way Halflight's `look.rs` does. Registering a pass from
a package is a runtime-code package (K3).
