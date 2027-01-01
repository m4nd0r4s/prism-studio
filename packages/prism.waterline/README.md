# prism.waterline

A lake, a river or a shore seen from the side, in pixel art, with a cut that shows what is under the water. You paint **masks** (shape, light, material) once; the package colours them with palettes picked for each hour and adds the sky, sun, moon, stars, clouds, mist, the mirror on the water, glints, rings, rain, light in the deep and a breeze in what is near the eye.

## A place

```ron
( id: "place", name: "Place", components: { "Waterline": ( back: "art/lagoa_back.png", front: "art/lagoa_front.png", palette: "art/lagoa.hours.ron", hour: 6.3 ) } )
```

with a `Camera2d` that shows 480 by 270 (`PixelCamera` of `prism.sprites`). A window of 1440 by 810 shows three screen pixels for each.

**A wide place.** The masks can be wider than the picture. `lake::set_view(x)` says which column of the place is at the left edge from the next frame on, the same one for every script. Scripts go on in pixels of the place. The land behind the water (`back`, above the horizon) goes by at 0.55 of the way, so for a place `w` wide its land needs `480 + (w - 480) * 0.55` columns; what is under the cut, and `front`, go the whole way. `far` is a mask of its own for mountains (0.18 of the way).

**Masks** are PNGs of 270 high, 480 wide or wider. Red is how much light the pixel has when the sun is on the left, blue when it is on the right, green is the material times 12, alpha what is there. Materials 1 to 8 are coloured by the palette; 9 is a window that is lit at night. Under the cut: 10 far bed, 11 near bed, 12 wood and stone, 13 weeds. The front mask uses 1 to 8.

**Palettes** (`*.hours.ron`) hold the colours from one hour to another and glide between keys, also through midnight: see `crate/src/hours.rs`.

## Scripts

`lake::` has the hour and the weather, and a **pixel canvas**, drawn anew each frame:

```gobo
use lake
lake::set_keel(boat_y)                                    // what is above shows in the mirror
lake::sprite("art/boat.png", x, y, false)
lake::swim("art/trout.png", fx, fy, true, 1.0, phase, 2.0, 0.0, 0.0)   // bends toward the tail
lake::line(tip_x, tip_y, lure_x, lure_y, 3.0, "ffffff", 0.5, 3)
lake::ripple(lure_x, 196.0, 0.5)
```

Bodies get the tint of the hour and a rim on the side of the light. Pictures under the cut are dimmed by the water.

## Limits

One place at a time, 480 by 270, six rings and four lights. The canvas is uploaded each frame (half a megabyte).
