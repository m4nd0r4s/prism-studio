//! The `.hours.ron` asset: the colours of a place, picked by hand for a few hours of the day. Between two keys the colours glide.
//!
//! ```ron
//! ( keys: [ ( from: 5.6, to: 7.6, sky: ["8da3c6", "c3ccd8", "f4e2c4"], cloud: ["a5b3cb", "fbf0e0"], sun: "ffe3b0", line: "fffaf0",
//!     mist: "e6e8e6", deep: ["566d80", "41586c", "1d2a38"], ink: "dcdcd8", water: "b4c0cf",
//!     materials: ["a3b3ca b5c2d3 ced6dd", ...eight of them: shade, middle, light] ), ... ] )
//! ```
use bevy::asset::{AssetLoader, LoadContext, io::Reader};
use bevy::prelude::*;
use serde::Deserialize;

/// How many colours the shader reads: thirteen named ones and eight materials of three.
pub const COLORS: usize = 13 + 8 * 3;
pub type Colors = [[f32; 3]; COLORS];

#[derive(Clone, Debug, Deserialize)]
struct KeyDef {
    from: f32,
    to: f32,
    sky: Vec<String>,
    cloud: Vec<String>,
    sun: String,
    line: String,
    mist: String,
    deep: Vec<String>,
    ink: String,
    water: String,
    materials: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct HoursDef {
    keys: Vec<KeyDef>,
}

/// The colours that hold between two hours.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub from: f32,
    pub to: f32,
    pub colors: Colors,
}

#[derive(Asset, TypePath, Clone, Debug, PartialEq)]
pub struct HourPalette {
    pub keys: Vec<Key>,
}

pub fn hex(text: &str) -> Result<[f32; 3], String> {
    let t = text.trim().trim_start_matches('#');
    if t.len() != 6 || !t.is_ascii() {
        return Err(format!("`{text}` is not a colour like 8da3c6"));
    }
    let part = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).map(|v| v as f32 / 255.0).map_err(|_| format!("`{text}` is not a colour"));
    Ok([part(0)?, part(2)?, part(4)?])
}

impl HourPalette {
    pub fn parse(text: &str) -> Result<Self, String> {
        let def: HoursDef = ron::from_str(text).map_err(|e| e.to_string())?;
        if def.keys.is_empty() {
            return Err("no keys".into());
        }
        let mut keys = Vec::new();
        let mut before = -1.0;
        for k in def.keys {
            if k.from < before || k.to < k.from || k.to > 24.0 {
                return Err(format!("the key from {} to {} is out of order (0 to 24, one after another)", k.from, k.to));
            }
            before = k.to;
            for (name, list, n) in [("sky", &k.sky, 3), ("cloud", &k.cloud, 2), ("deep", &k.deep, 3)] {
                if list.len() != n {
                    return Err(format!("{name}: {} colours, not {n}", list.len()));
                }
            }
            let named = k.sky.iter().chain(&k.cloud).chain([&k.sun, &k.line, &k.mist]).chain(&k.deep).chain([&k.ink, &k.water]);
            let mut all = named.map(|c| hex(c)).collect::<Result<Vec<_>, _>>()?;
            if k.materials.len() != 8 {
                return Err(format!("{} materials, not 8", k.materials.len()));
            }
            for m in &k.materials {
                let three = m.split_whitespace().map(hex).collect::<Result<Vec<_>, _>>()?;
                if three.len() != 3 {
                    return Err(format!("`{m}`: a material is shade, middle and light"));
                }
                all.extend(three);
            }
            keys.push(Key { from: k.from, to: k.to, colors: all.try_into().expect("counted") });
        }
        Ok(Self { keys })
    }

    /// The colours at an hour (0 to 24); the last key glides into the first through midnight.
    pub fn at(&self, hour: f32) -> Colors {
        let h = hour.rem_euclid(24.0);
        if let Some(k) = self.keys.iter().find(|k| h >= k.from && h <= k.to) {
            return k.colors;
        }
        let n = self.keys.len();
        let next = self.keys.iter().position(|k| k.from > h).unwrap_or(0);
        let (a, b) = (&self.keys[(next + n - 1) % n], &self.keys[next]);
        let gap = (b.from - a.to).rem_euclid(24.0).max(1e-3);
        let t = ((h - a.to).rem_euclid(24.0) / gap).clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        std::array::from_fn(|i| std::array::from_fn(|c| a.colors[i][c] + (b.colors[i][c] - a.colors[i][c]) * t))
    }
}

#[derive(Default, TypePath)]
pub struct HourPaletteLoader;
impl AssetLoader for HourPaletteLoader {
    type Asset = HourPalette;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(&self, reader: &mut dyn Reader, _: &(), _: &mut LoadContext<'_>) -> Result<HourPalette, std::io::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        HourPalette::parse(&String::from_utf8_lossy(&bytes)).map_err(std::io::Error::other)
    }
    fn extensions(&self) -> &[&str] {
        &["hours.ron"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(from: f32, to: f32, c: &str) -> String {
        let m = format!("\"{c} {c} {c}\"");
        format!("( from: {from}, to: {to}, sky: [\"{c}\",\"{c}\",\"{c}\"], cloud: [\"{c}\",\"{c}\"], sun: \"{c}\", line: \"{c}\", mist: \"{c}\", deep: [\"{c}\",\"{c}\",\"{c}\"], ink: \"{c}\", water: \"{c}\", materials: [{}] )", vec![m; 8].join(","))
    }

    #[test]
    fn colours_hold_and_glide_also_through_midnight() {
        let p = HourPalette::parse(&format!("( keys: [{},{}] )", key(6.0, 8.0, "000000"), key(20.0, 22.0, "ffffff"))).unwrap();
        assert_eq!(p.at(7.0)[0][0], 0.0);
        assert_eq!(p.at(21.0)[36][2], 1.0);
        assert!((p.at(14.0)[0][0] - 0.5).abs() < 1e-3);
        assert!((p.at(2.0)[0][0] - 0.5).abs() < 1e-3, "midnight is between the last and the first");
        assert!(p.at(23.0)[0][0] > 0.5 && p.at(5.0)[0][0] < 0.5);
    }

    #[test]
    fn mistakes_are_named() {
        assert!(HourPalette::parse("( keys: [] )").is_err());
        assert!(HourPalette::parse(&format!("( keys: [{}] )", key(6.0, 8.0, "00zz00"))).unwrap_err().contains("colour"));
        assert!(HourPalette::parse(&format!("( keys: [{},{}] )", key(9.0, 10.0, "000000"), key(2.0, 3.0, "000000"))).unwrap_err().contains("order"));
    }
}
