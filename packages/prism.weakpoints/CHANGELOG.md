# Changelog

## 0.1.0

- First version.
- `made_by` on a point and `weakpoints::chain`: blows of a kind in a row make a point (called by `judge::judge`).
- `weakpoints::watch` (seconds of watching become experience in a facet) and `weakpoints::felt` (a blow of a kind its nature cares about is experience in `nature`).
- The notebook page shows a facet with no experience as `Name ???  0/first`, and only the steps reached for the others.

## Unreleased

- `species_id`, `facet_count`, `facet_name`, `facet_known`, `facet_total`, `facet_notes`, `species_tried`: the notebook of a species as numbers and notes, for a game that draws its own pages.
- `drawn: (x, y)` on a point: where it is on the picture of the creature, as fractions of the picture (0 when not marked). `species_point_count`, `species_point_name`, `species_point_known` (the "side" step for points in plain sight, "hidden" for the others), `species_point_x`, `species_point_y`: the weak points a player has found, to mark on a drawing.
- `Lore.folder` (default `data/creatures`): the data of every species in a save's lore is loaded again (`<folder>/<species>.data.ron`), so the notebook knows species the player met in an earlier session before any creature of them is in the world.
