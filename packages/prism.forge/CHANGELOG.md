# Changelog

## Unreleased
- The piece turns about its length to any angle (`Input.roll_held`: held, free; `Input.flip` half a turn) and tips (`Input.tilt_held`, `Input.level`): `Hand::roll_angle`, `Hand::lay`, `Hand::view_pitch` (the camera rises a little with the bar on its edge), `Poses.laid`, `Poses.tongs_roll`; the bar rests on the places that really touch the anvil and a blow where it does not touch bends it (`Bar::hit_laid`); the card says TURNED / TIPPED. `tools::tongs_rolled` and `workpiece::mesh_laid` draw the tongs with the handles where the hand is and the bar as it lies. The test smith is unchanged.
- Roll the piece onto its edge and back (`Input.roll`, `Hand::roll`, `Hand::rolled`, `Hand::rolling`): animated, with its own hit-testing, shown on the card (FLAT / ON EDGE); the hot iron glows stronger and fades in smoothly.

## 0.4.0
- Two more stations: 5 Haft (the drawknife, sandpaper and saw on a block of wood) and 6 Mount (slide the head on, drive the wedge, try it on the dummy); the camera at the mount stands wider.
- The test smith (`Auto`) forges axes, maces, hammers, spears (drawn to a point and a tang) and chisels, mends worn pieces (`Plan::Repair`), carves a haft from any billet and mounts it (`Plan::Mount`); `Auto::stage()` names the phase and the mounting try for shots; `auto::headless` beats a bar with no screen.
- `Hand::with_skill`: the smith's level and body steady the hand (the aim ring shrinks), shown by `forge::steady()`.

## 0.3.1
- Forging without a guide: a `Ghost` of length 0 draws no chalk, and a measure with no goal shows only its own number (`Measure::text`, `progress`, `fit`).

## 0.3.0
- The bar reads as iron: `Kind::Iron` with an outline in its uv, dark iron when cold, a heat band when it glows (cooler at the edges and towards the tongs); the jaws of the tongs are shorter and darker so they do not hide it.
- The coal bed is lumps of dark charcoal with a seed in the uv (`tools::coals()` is now plain `Parts`; `glow_coals` and `Lump` are gone: the game's coal shader does the glow).
- A ring at the fire (`RingKind::Fire`).
- The camera stands closer at every station (`layout::zoom_cm`), and the anvil is looked at from the left of its middle, where the bar is.

## 0.2.0
- Flames are cards for a game shader (`tools::flame_cards`); the coal bed is finer and breathes with the bellows.
- The aim ring (`Poses.ring`, `RingKind`, `tools::aim_quad`).
- The screen is smaller: `Hud` has measures with target and fit, one hint line; the `forge` module drops `stations`/`measures` for `station`, `station_name`, `grade`, `measure_name`, `measure`.

## 0.1.0
- First version: shapes, tools, the bar mesh, the hand with four stations, the test smith and the `forge` module.
