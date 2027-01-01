# Changelog

## Unreleased

- `wash.wesl` is quicker: the stains share the octaves of their two sizes (four, where six were drawn). They look the same and do not jump when the size changes.
- `Wash::closing` and `wash::set_closing`: soot comes in from the border of the sheet (fear, a faint, the end of a scene). `wash::set_boil`: a script can make the lines tremble.
- `WashBeam`: a search light's beam is painted at night, in the air and as a pool of colour on what it falls on, water too; `wash::set_beam_length`, `wash::set_beam_spread` and `wash::set_beam_color` focus and tint it (with the `SpotLight` beside it).

## 2.0.0

- `watercolour.wesl` can be copied for a variant with other pipeline settings (`cull: None` for leaves, cloth and nets), which failed before.

- Now a runtime package: `Wash` on the camera paints the whole picture, watercolour by day and charcoal by night with oil paint where a warm lamp falls (`post/wash.wesl`); `WashAnchor` for the thing that moves near the camera; the `wash` Gobo module.
- The materials and the older post shaders are as they were. A project that only used those now has to accept a crate.

## 1.1.0

- The assets are copied into the project (`assets/packages/prism_watercolour/`) on install; the materials name each other, and the shader, by those project paths, so the watercolour surface loads and draws.

## 1.0.0

- The watercolour surface and its wall, floor and pedestal variants.
- The painterly, edges and paper post shaders, as source.
