# Changelog

## Unreleased

- The icon `secret` (a keyhole): what a game hides, in colour when found and faded when only heard of (`prism.secrets`, pavio-jogo-81e.1).

## 1.2.0

- A map that starts blank (`MapKnown`, `minimap::fog(true)`): the ground shows only where the player sees (`minimap::eye`, 25 m), where they have seen before (squares of 8 m that never fade) and where a sheet draws it. The rest is paper. `minimap::see`, `see_at`, `known_count`, `known_save`/`known_load`/`known_version`/`known_clear`, `ground_at`.
- Sheets draw the ground: `minimap::fix_area(id, centre, radius, shift)` draws a disc round a place, shifted by the error of whoever drew it; `fix_drop`, `fix_clear`, `fix_count`. Seen ground always wins over a sheet.
- `Scene::draw_known`. Without fog nothing changes.
- The `quarry` icon had a row of eight texels.

## 1.1.0

- Places that are learned (1.1.0): `MapPlaces` and `minimap::place_add`, `place_hear`, `place_visit`, `place_state`, `place_nearest`, `place_name`, `places_save`, `places_load`, `places_version`, `places_clear`. Heard-of places are drawn faded, visited ones in colour, each with a seven-texel icon (`smithy`, `bakery`, `tavern`, `market`, `archive`, `temple`, `healing`, `guard`, `master`, `flag`); the middle of the map coming within a place's reach is a visit.
- `Minimap::hover`: a big map finds the place under the pointer (`hover_name`, `hover_state`, `hover_at`); `pointer_at` and `pointer_clear` replace the mouse in tests. A map that is not on the screen is no longer drawn.

- `minimap::show_way`: the way can show on the map, on the ground and at the edge of the screen, each on its own.
- The compass: a ring with N, E, S and W that turns with the camera. `Minimap::compass` and `minimap::compass(shown)` turn it off.
- `MapGuide::trail`: points along the route for a trail in the world.

## 1.0.0

- The first version.
