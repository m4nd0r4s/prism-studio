//! The region map: a painted picture of the world. One pixel is one square of `cell` metres.
//! Red says which zone the square belongs to (0: none, 1: the first of `zones`, ...), green is a set of features
//! (bit 0 is the first of `features`: `water`, `trail`, `plot`...). Blue is free for the game.
use bevy::asset::{Asset, AssetLoader, LoadContext, io::Reader};
use bevy::math::Vec2;
use bevy::reflect::TypePath;
use serde::Deserialize;

/// The light of a zone: what a game that has light parameters can blend in while the player stands there.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub sky: [f32; 3],
    pub ground: [f32; 3],
    pub power: f32,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Zone {
    pub id: String,
    pub name: String,
    /// For a map or an editor: a colour of the zone.
    pub colour: [u8; 3],
    pub light: Option<Light>,
}

/// A named point of the map (a glade, a lair) that scripts can ask for.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Spot {
    pub id: String,
    pub at: [f32; 2],
}

#[derive(Deserialize)]
struct Values {
    map: String,
    corner: (f32, f32),
    cell: f32,
    #[serde(default)]
    features: Vec<String>,
    #[serde(default)]
    places: Vec<Spot>,
    zones: Vec<Zone>,
}

#[derive(Deserialize)]
#[serde(rename = "Regions")]
struct File {
    #[allow(dead_code)]
    version: u32,
    r#type: String,
    values: Values,
}

/// The `.regions.ron` text: what it says and the path of its picture, relative to the asset root.
pub struct Header {
    pub map: String,
    pub corner: Vec2,
    pub cell: f32,
    pub features: Vec<String>,
    pub zones: Vec<Zone>,
    pub places: Vec<Spot>,
}

pub fn read_header(text: &str) -> Result<Header, String> {
    let options = ron::Options::default().with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME);
    let file: File = options.from_str(text).map_err(|e| e.to_string())?;
    if file.r#type != "Regions" {
        return Err(format!("its type is `{}`, not `Regions`", file.r#type));
    }
    let v = file.values;
    if v.cell <= 0.0 {
        return Err("`cell` must be positive".into());
    }
    if v.features.len() > 8 {
        return Err("a map has at most 8 features (one bit of the green channel each)".into());
    }
    if v.zones.len() > 255 {
        return Err("a map has at most 255 zones".into());
    }
    for (i, z) in v.zones.iter().enumerate() {
        if z.id.is_empty() {
            return Err(format!("zone {i} has no `id`"));
        }
        if v.zones.iter().take(i).any(|o| o.id == z.id) {
            return Err(format!("two zones are called `{}`", z.id));
        }
    }
    Ok(Header { map: v.map, corner: Vec2::new(v.corner.0, v.corner.1), cell: v.cell, features: v.features, zones: v.zones, places: v.places })
}

#[derive(Asset, TypePath, Debug)]
pub struct RegionMap {
    pub zones: Vec<Zone>,
    pub features: Vec<String>,
    pub places: Vec<Spot>,
    pub corner: Vec2,
    pub cell: f32,
    pub width: usize,
    pub height: usize,
    red: Vec<u8>,
    green: Vec<u8>,
}

impl RegionMap {
    /// Builds a map from its header and the bytes of its picture (a PNG, RGB or RGBA, 8 bits).
    pub fn from_png(header: Header, png_bytes: &[u8]) -> Result<RegionMap, String> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
        decoder.set_transformations(png::Transformations::EXPAND);
        let mut reader = decoder.read_info().map_err(|e| format!("{}: {e}", header.map))?;
        let mut buffer = vec![0; reader.output_buffer_size().ok_or("the picture is too big")?];
        let info = reader.next_frame(&mut buffer).map_err(|e| format!("{}: {e}", header.map))?;
        let channels = match info.color_type {
            png::ColorType::Rgb => 3,
            png::ColorType::Rgba => 4,
            other => return Err(format!("{}: the picture must be RGB or RGBA, not {other:?}", header.map)),
        };
        if info.bit_depth != png::BitDepth::Eight {
            return Err(format!("{}: the picture must have 8 bits a channel", header.map));
        }
        let (width, height) = (info.width as usize, info.height as usize);
        let mut red = Vec::with_capacity(width * height);
        let mut green = Vec::with_capacity(width * height);
        for pixel in buffer[..info.buffer_size()].chunks_exact(channels) {
            red.push(pixel[0]);
            green.push(pixel[1]);
        }
        if let Some(&most) = red.iter().max()
            && most as usize > header.zones.len()
        {
            return Err(format!("{}: the picture uses zone {most}, but the map names {}", header.map, header.zones.len()));
        }
        Ok(RegionMap { zones: header.zones, features: header.features, places: header.places, corner: header.corner, cell: header.cell, width, height, red, green })
    }

    /// A map made of numbers (for tests and tools): `zone_of_cell` and `features_of_cell` are row after row.
    pub fn from_cells(header: Header, width: usize, height: usize, red: Vec<u8>, green: Vec<u8>) -> RegionMap {
        RegionMap { zones: header.zones, features: header.features, places: header.places, corner: header.corner, cell: header.cell, width, height, red, green }
    }

    fn cell_of(&self, p: Vec2) -> Option<usize> {
        let q = (p - self.corner) / self.cell;
        (q.x >= 0.0 && q.y >= 0.0 && (q.x as usize) < self.width && (q.y as usize) < self.height).then(|| q.y as usize * self.width + q.x as usize)
    }

    /// A named point of the map.
    pub fn spot(&self, id: &str) -> Option<Vec2> {
        self.places.iter().find(|s| s.id == id).map(|s| Vec2::new(s.at[0], s.at[1]))
    }

    pub fn zone_index(&self, id: &str) -> Option<usize> {
        self.zones.iter().position(|z| z.id == id)
    }

    pub fn feature_bit(&self, id: &str) -> Option<u8> {
        self.features.iter().position(|f| f == id).map(|i| 1 << i)
    }

    /// The zone at a point (x, z), if the map names one there.
    pub fn zone_at(&self, p: Vec2) -> Option<usize> {
        let r = self.red[self.cell_of(p)?];
        (r > 0).then(|| r as usize - 1)
    }

    pub fn features_at(&self, p: Vec2) -> u8 {
        self.cell_of(p).map_or(0, |i| self.green[i])
    }

    /// Is the feature on this square, or on one of the squares `within` metres around?
    pub fn near(&self, p: Vec2, bit: u8, within: f32) -> bool {
        if self.features_at(p) & bit != 0 {
            return true;
        }
        let steps = (within / self.cell).ceil() as i32;
        for dz in -steps..=steps {
            for dx in -steps..=steps {
                let q = p + Vec2::new(dx as f32, dz as f32) * self.cell;
                if q.distance(p) <= within + self.cell * 0.5 && self.features_at(q) & bit != 0 {
                    return true;
                }
            }
        }
        false
    }

    /// Square metres of a zone inside the circles (a point under two circles counts once), measured on a sparser grid: `stride` squares apart.
    pub fn area_in(&self, zone: usize, centres: &[Vec2], radius: f32, stride: usize) -> f32 {
        let step = self.cell * stride.max(1) as f32;
        let mut total = 0.0;
        for (i, c) in centres.iter().enumerate() {
            let n = (radius / step).ceil() as i32;
            for dz in -n..=n {
                for dx in -n..=n {
                    let p = *c + Vec2::new(dx as f32, dz as f32) * step;
                    if p.distance(*c) > radius || centres[..i].iter().any(|o| o.distance(p) <= radius) {
                        continue;
                    }
                    if self.zone_at(p) == Some(zone) {
                        total += step * step;
                    }
                }
            }
        }
        total
    }
}

#[derive(Default, TypePath)]
pub struct RegionLoader;

impl AssetLoader for RegionLoader {
    type Asset = RegionMap;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(&self, reader: &mut dyn Reader, _: &(), context: &mut LoadContext<'_>) -> Result<RegionMap, std::io::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let header = read_header(&String::from_utf8_lossy(&bytes)).map_err(std::io::Error::other)?;
        let picture = context.read_asset_bytes(header.map.clone()).await.map_err(std::io::Error::other)?;
        RegionMap::from_png(header, &picture).map_err(std::io::Error::other)
    }
}
