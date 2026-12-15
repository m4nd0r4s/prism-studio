//! `prism.tilemap`: a runtime package for a grid of 3D tiles.
//!
//! A map is an entity with [`TileMap`] (the palette and the cell size) and one child entity per
//! [`TileLayer`] (the cells, and a height: the layer's own `Transform`). The tiles come from a
//! *tile palette*, the asset `*.tilepalette.ron` ([`TilePalette`]). [`PrismPackagePlugin`] draws
//! every layer as **one mesh per chunk and tile kind** (a chunk is `TileMap.chunk` x `TileMap.chunk`
//! cells), rebuilt only for a layer whose cells, map or palette changed.
//!
//! The cells are text, so the Studio's editor extension can write them as one undoable edit and a
//! scene file stays readable: `"x,z,tile;x,z,tile"`, the tile being an index into the palette.
//! See [`cells`].
pub mod cells;
pub mod chunks;
pub mod palette;

pub use cells::{Cell, parse_cells, write_cells};
pub use chunks::TileChunk;
pub use palette::{Tile, TilePalette};

use bevy::prelude::*;

/// A grid of tiles: which palette it uses and how big a cell is. Add one [`TileLayer`] child per
/// layer of tiles.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct TileMap {
    /// The palette asset, as an asset path (`tiles/dungeon.tilepalette.ron`).
    pub palette: String,
    /// The side of one cell, in world units. A tile sits in its cell: x and z of the cell times this.
    pub cell: f32,
    /// How many cells a chunk is on a side: one mesh per chunk and tile kind.
    pub chunk: u32,
}

impl Default for TileMap {
    fn default() -> Self {
        TileMap {
            palette: String::new(),
            cell: 1.0,
            chunk: 16,
        }
    }
}

/// One layer of a [`TileMap`], a child of the map entity. Its `Transform` lifts it (y).
#[derive(Component, Reflect, Clone, Debug, Default, PartialEq)]
#[reflect(Component, Default)]
pub struct TileLayer {
    /// The cells, `"x,z,tile;x,z,tile"`; see [`parse_cells`].
    pub cells: String,
}

/// The plugin the generated `prism_packages` crate adds.
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<TileMap>().register_type::<TileLayer>();
        palette::add(app);
        chunks::add(app);
    }
}
