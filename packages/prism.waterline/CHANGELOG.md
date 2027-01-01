# Changelog

## 0.2.0

- A place can be wider than the picture: masks of any width, and `lake::set_view` / `lake::view` for the part that is seen. Everything a script draws, asks or lights is in pixels of the place.
- `Waterline::far` and `lake::set_far`: a mask for the land far away. It and the land behind the water go by slower than the place.
- Swimmers keep more of their own colour at night. A light outside the view takes no slot.

## 0.1.0

- `Waterline`, the `.hours.ron` palettes, the pixel canvas and the `lake` Gobo module.
