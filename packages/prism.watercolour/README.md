# Watercolour

The look of Halflight's H0 spike, as content.

**Surface** (works as it is): `materials/watercolour.mat.ron` is a lit, fully rough painted
surface (pigment wash, granulation, pigment pooling at the border of a face); `wall`, `floor` and
`pedestal` are variants. Reference them as `pkg://prism.watercolour/materials/wall.mat.ron`.

**Post** (shaders only): `post/painterly.wesl` (wobble, Kuwahara, colour bleed, luminous bypass),
`post/edges.wesl` (painted edges from depth and normals) and `post/paper.wesl` (grain, tint,
vignette). A post pass is *registered in Rust* with `#[post(shader = "…")]`, and Prism does not
load a post shader from a package yet, so these ship as source: copy them into the game
(*Make local copy*) and register them the way Halflight's `look.rs` does. Registering a pass from
a package is a runtime-code package (K3).
