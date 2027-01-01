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

## The painted camera (2.0)

Put `Wash` on a `Camera3d` that has `"Msaa": Off`. `night` goes from 0 (watercolour) to 1 (charcoal); between them the soot eats the paint from one side. The sky is painted where the scene has nothing. With `prism.sea`, set `water` to the sea level. Put `WashAnchor` on the player's vehicle, so that its paint moves with it.

Put `WashBeam` on a search light (the entity of the `SpotLight`): at night its beam shows in the air, and a pool of colour where it falls. The beam itself casts no shadow: give `wash::set_beam_length(light, metres)` the distance of a ray cast, so that it ends on what it meets. One beam is painted.

Gobo: `wash::set_night(n)`, `wash::night()`, `wash::set_strength(s)`, `wash::set_closing(c)`, `wash::set_boil(n)`, `wash::set_beam_length(light, m)`.

Cost: one full-screen pass with about 40 texture reads and a lot of noise. On an Apple M4 Pro the whole test scene took about 16 ms at 2560x1440 (another game was running); it has not been measured on a weaker GPU.
