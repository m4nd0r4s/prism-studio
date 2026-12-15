# Tile map

A grid of 3D tiles for a level: a **tile palette** asset, a **`TileMap`** component that draws the tiles as one mesh
per chunk, and a Studio tool to **paint, erase, fill and draw rectangles** of them on layers.

A **runtime** package (Rust that runs in the game) and an **editor-tool** (the panel and the viewport tool).

```sh
prism pkg install prism.tilemap --yes        # then rebuild; main.rs adds PrismPackagesPlugin once
```

## Use it

1. Open a scene and choose **Tools > Tile map > Add tile map**. It adds an entity `Tile map` (a `TileMap`) with a
   first layer `Layer 0` (a `TileLayer`) and, if the project has none, `tiles/dungeon.tilepalette.ron`.
2. The Tile map panel opens and the tool is on (**Cmd+Alt+T** later). Pick a tile and a tool, then drag over the
   ground of the viewport.

| Tool | What a drag does |
|---|---|
| Paint | puts the tile in every cell under the pointer, with no gaps on a fast drag |
| Erase | takes the tiles away |
| Rect | puts the tile in the rectangle between the press and the release (at most 128 x 128) |
| Fill | replaces the connected cells that hold what the clicked cell holds, inside a window of 32 cells round the click |

Hold **Alt** to erase with Paint or Rect. Each stroke, rectangle or fill is **one undo step** (Cmd+Z takes it back).

**Layers** are the children of the map with a `TileLayer`. Add one in the panel (it is lifted one unit above the
highest) or move a layer with its Transform: the height of a layer is its `y`. Clear and Remove are in the panel.
A map keeps at least one layer.

## The palette

A palette is a file `tiles/<name>.tilepalette.ron`, **one tile a line** (the Studio reads it line by line):

```ron
(
    name: "Dungeon",
    tiles: [
        ( name: "Floor", size: (1.0, 0.2, 1.0), color: (0.42, 0.42, 0.46), roughness: 0.9 ),
        ( name: "Wall", size: (1.0, 2.0, 1.0), color: (0.30, 0.31, 0.36) ),
        ( name: "Torch", size: (0.3, 0.5, 0.3), offset: (0.0, 2.0, 0.0), color: (1.0, 0.6, 0.2), emissive: Some((1.0, 0.5, 0.1)) ),
    ],
)
```

A tile is a box: `size` is the footprint (x, z) and the height (y), `offset` moves it from the middle of its cell
(`y` lifts it off the floor of the layer), then `color`, `metallic`, `roughness` and an optional `emissive`.
The generator **New tile palette** (Assets > Generate) writes a starter set: Dungeon, Garden or Blocks.

A cell holds the **number** of its tile in the list (the first is 0). Reorder the file and the maps change: add new
tiles at the end.

## The component

```ron
// in a scene file
( id: "map", name: "Tile map",
  components: { "TileMap": ( palette: "tiles/dungeon.tilepalette.ron", cell: 1.0, chunk: 16 ) } ),
( id: "floor", name: "Layer 0", parent: "map",
  components: { "TileLayer": ( cells: "0,0,0;1,0,0;0,1,1" ) } ),
```

* `palette`: the asset path of the palette.
* `cell`: the side of a cell in world units. Cell `(x, z)` is the square from `(x, z) * cell` on the map's ground.
* `chunk`: how many cells a mesh covers on a side (16 by default). A chunk is **one mesh per tile kind**, so a
  50 x 50 map of 4 kinds is at most 40 draws, whatever the tile count; change the cells of a layer and only that
  layer is rebuilt.
* `cells` is text, `"x,z,tile;x,z,tile"`, so it reads in a diff and one stroke is one edit.

The meshes are children of the layer (`TileChunk`), plain Bevy `Mesh3d` and `StandardMaterial`, lit and shadowed.
A script can change a layer with the usual field access on the `TileLayer.cells` text.

## Limits (1.0)

* **The Studio viewport shows the tiles as outline boxes** (the Edit viewport does not run the package's Rust);
  the meshes are drawn in Play and in a built game.
* The painting grid is the ground plane under the layer (`y` of the layer's origin); a click on a tall tile still
  paints the cell under the pointer on the plane, not on top of the tile.
* A tile is a coloured box. Meshes from glTF, rotation of a tile and per-cell neighbours (auto-tiling) are not in
  1.0.
* The overlay stops at 3 000 boxes (a long row of one tile is one box).
* The map's own rotation and scale are not applied to the painting plane; keep the map unrotated while you paint.
* No Gobo API yet: change a layer through the `TileLayer.cells` text.
