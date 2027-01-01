# prism.sprites (Sprites 2D)

2D sprite animation for Prism games, as data and components, usable from scenes, prefabs and Gobo.

## Sheets (`*.sheet.ron`)

```ron
(
    cell: (100, 100),     // one frame, pixels
    pivot: (50, 58),      // where the entity stands in the cell (pixels from top left; default the middle)
    dir: "Soldier/",      // optional sub-folder for the images
    clips: [
        (name: "idle",   image: "Soldier_Idle.png", fps: 8),
        (name: "attack", image: "Soldier_Attack01.png", fps: 12, looped: false, events: [(4, "hit")]),
    ],
)
```

`frames` defaults to every cell of the image (strip or grid). `cell` can be set per clip. An image path starting with `/` is from the asset root.

## Components

| Component | What it does |
|---|---|
| `Flipbook { sheet, clip, speed, flip_x, paused }` | plays a clip on the entity's `Sprite` (added when missing); the pivot becomes the sprite's `Anchor` |
| `PixelCamera { width, height }` | on a `Camera2d`: always shows at least that many pixels of the art |
| `Pixelated { nearest }` | nearest filtering for a plain `Sprite` (flipbook images are always nearest) |
| `Parallax { factor }` | a layer that moves `factor` of the camera's motion |

## Gobo: `sprite::`

`play(e, clip)`, `restart(e, clip)`, `clip(e)`, `frame(e)`, `finished(e)`, `fired(e, event)`, `set_flip(e, b)`, `flipped(e)`, `set_speed(e, s)`, `set_paused(e, b)`, `set_sheet(e, path)`, `tint(e, r, g, b, a)`, `flash(e, r, g, b, seconds)`.

Frame events are raised when a clip enters the frame and read the next script tick with `fired`.
`use pkg::prism_sprites::lib` adds `lib::face(e, dir)` and `lib::hit_flash(e)`.

## Limits

- `flash` multiplies the sprite toward a colour (no additive white flash yet: needs a sprite material).
- No y-sorting, no sorting layers: use the z of the `Transform`.
- Aseprite files are not read directly: export strips (File ▸ Export Sprite Sheet ▸ horizontal strip), then write the sheet.
