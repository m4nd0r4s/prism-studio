# Changelog

## 1.0.0

- Runtime: the components `TileMap { palette, cell, chunk }` and `TileLayer { cells }` (Add Component > Tile map),
  the tile palette asset `*.tilepalette.ron`, and `PrismPackagePlugin`, which draws every layer as one merged mesh
  per chunk and tile kind and rebuilds only the layer that changed.
- Studio: a Tile map panel and viewport tool (Paint, Erase, Rect, Fill, Alt to erase, layers), the tiles of the map
  over the viewport, "Add tile map" and "Add layer" commands, the `Tile palette` asset kind with a card and an
  inspector, and a "New tile palette" generator (Dungeon, Garden and Blocks starter sets).
- Every stroke, rectangle and fill is one undo step (one edit of `TileLayer.cells`).
