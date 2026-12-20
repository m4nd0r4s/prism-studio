# Changelog

## Unreleased

- Places that are learned (1.1.0): `MapPlaces` and `minimap::place_add`, `place_hear`, `place_visit`, `place_state`, `place_nearest`, `place_name`, `places_save`, `places_load`, `places_version`, `places_clear`. Heard-of places are drawn faded, visited ones in colour, each with a seven-texel icon (`smithy`, `bakery`, `tavern`, `market`, `archive`, `temple`, `healing`, `guard`, `master`, `flag`); the middle of the map coming within a place's reach is a visit.
- `Minimap::hover`: a big map finds the place under the pointer (`hover_name`, `hover_state`, `hover_at`); `pointer_at` and `pointer_clear` replace the mouse in tests. A map that is not on the screen is no longer drawn.

- `minimap::show_way`: the way can show on the map, on the ground and at the edge of the screen, each on its own.
- The compass: a ring with N, E, S and W that turns with the camera. `Minimap::compass` and `minimap::compass(shown)` turn it off.
- `MapGuide::trail`: points along the route for a trail in the world.

## 1.0.0

- The first version.
