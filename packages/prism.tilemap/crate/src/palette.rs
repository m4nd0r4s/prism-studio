//! The tile palette asset (`*.tilepalette.ron`):
//!
//! ```text
//! (
//!     name: "Dungeon",
//!     tiles: [
//!         ( name: "Floor", size: (1.0, 0.2, 1.0), color: (0.42, 0.42, 0.46) ),
//!         ( name: "Wall",  size: (1.0, 2.0, 1.0), color: (0.3, 0.31, 0.36), roughness: 0.9 ),
//!     ],
//! )
//! ```
//!
//! A tile is a box: `size` in world units (x and z are the footprint, y the height), `offset`
//! from the centre of the cell's floor (y: lift), a colour, `metallic`, `roughness` and an
//! optional `emissive` colour. The editor extension reads the same file line by line, so keep one
//! tile per line.

use bevy::asset::{AssetLoader, LoadContext, io::Reader};
use bevy::prelude::*;
use serde::Deserialize;

/// One kind of tile.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Tile {
    /// The name in the palette.
    pub name: String,
    /// The box, in world units.
    #[serde(default = "unit")]
    pub size: [f32; 3],
    /// From the middle of the cell, on the floor of the layer.
    #[serde(default)]
    pub offset: [f32; 3],
    /// The base colour (sRGB).
    #[serde(default = "grey")]
    pub color: [f32; 3],
    /// Metallic, 0 to 1.
    #[serde(default)]
    pub metallic: f32,
    /// Perceptual roughness, 0 to 1.
    #[serde(default = "half")]
    pub roughness: f32,
    /// Light the tile gives off (sRGB), if any.
    #[serde(default)]
    pub emissive: Option<[f32; 3]>,
}

fn unit() -> [f32; 3] {
    [1.0; 3]
}
fn grey() -> [f32; 3] {
    [0.7; 3]
}
fn half() -> f32 {
    0.5
}

/// The palette asset.
#[derive(Asset, TypePath, Clone, Debug, PartialEq, Deserialize)]
pub struct TilePalette {
    /// What it is called.
    #[serde(default)]
    pub name: String,
    /// The tiles; a cell holds an index into this list.
    pub tiles: Vec<Tile>,
}

impl TilePalette {
    /// Reads a palette from its text.
    pub fn parse(text: &str) -> Result<TilePalette, String> {
        ron::from_str(text).map_err(|e| e.to_string())
    }
}

#[derive(Default, TypePath)]
struct TilePaletteLoader;

/// Why a palette did not load.
#[derive(Debug)]
pub struct PaletteError(String);

impl std::fmt::Display for PaletteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PaletteError {}

impl AssetLoader for TilePaletteLoader {
    type Asset = TilePalette;
    type Settings = ();
    type Error = PaletteError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        _load_context: &mut LoadContext<'_>,
    ) -> Result<TilePalette, PaletteError> {
        let mut bytes = Vec::new();
        reader
            .read_to_end(&mut bytes)
            .await
            .map_err(|e| PaletteError(e.to_string()))?;
        let text = String::from_utf8(bytes).map_err(|e| PaletteError(e.to_string()))?;
        TilePalette::parse(&text).map_err(PaletteError)
    }

    fn extensions(&self) -> &[&str] {
        &["tilepalette.ron"]
    }
}

pub(crate) fn add(app: &mut App) {
    app.init_asset::<TilePalette>()
        .register_asset_loader(TilePaletteLoader);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_palette_reads_with_defaults() {
        let p = TilePalette::parse(
            "( name: \"D\", tiles: [ ( name: \"Floor\", size: (1.0, 0.2, 1.0) ),\n ( name: \"Lamp\", color: (1.0, 0.9, 0.5), emissive: Some((1.0, 0.8, 0.3)) ) ] )",
        )
        .unwrap();
        assert_eq!(p.tiles.len(), 2);
        assert_eq!(p.tiles[0].color, [0.7; 3]);
        assert_eq!(p.tiles[1].size, [1.0; 3]);
        assert!(p.tiles[1].emissive.is_some());
        assert!(TilePalette::parse("(tiles: 3)").is_err());
    }
}
