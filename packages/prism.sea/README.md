# prism.sea

An open sea to sail on. Give `Sea` to one empty entity: its height is the sea level, and the surface follows the camera out to the horizon. Give `Floats` to a boat, a buoy or a barrel and it rides the same waves that are drawn (the swell is computed on both the GPU and the CPU).

- `Sea`: `waves` (height), `wind` (degrees), `foam`, `shore`, `ripples`, and the colours.
- `Floats`: `length`, `beam`, `draft`, `lag`, `heading` (radians; the package writes the rotation), `lean`, `wake`.
- Gobo: `sea::height(x, z)`, `sea::set_waves(h)`, `sea::set_wind(degrees)`, `sea::steer(e, heading, lean)`.

The camera needs `DepthPrepass` and `Msaa: Off` for the foam along the shore. One body at a time draws a wake, and it is straight: it does not bend behind a boat that turns.
