//! The `.sheet.ron` asset: the clips of one character or object, each a strip (or grid) image cut
//! into cells, with a speed, a loop flag and named frame events. A sheet is plain data, so any
//! sprite pack (Aseprite exports, strip packs such as Zerie's) is described without code:
//!
//! ```ron
//! (
//!     cell: (100, 100),          // the size of one frame, in pixels
//!     pivot: (50, 58),           // the point of the cell that sits on the entity (the feet), in pixels from the top left
//!     dir: "Soldier/",           // optional: clip images are relative to the sheet's folder + this
//!     clips: [
//!         (name: "idle", image: "Soldier_Idle.png", fps: 8),
//!         (name: "attack", image: "Soldier_Attack01.png", fps: 12, looped: false, events: [(4, "hit")]),
//!     ],
//! )
//! ```
//!
//! `frames: 0` (the default) means "as many cells as fit": the width of a strip divided by the
//! cell, times the rows.
use bevy::asset::{AssetLoader, LoadContext, io::Reader};
use bevy::prelude::*;
use serde::Deserialize;

/// One clip as written in the file.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ClipDef {
    pub name: String,
    /// The image, relative to the sheet's folder (and `dir`); a path starting with `/` is from the asset root.
    pub image: String,
    /// Frames to play; 0 = every cell of the image.
    #[serde(default)]
    pub frames: u32,
    /// Frames per second.
    #[serde(default = "ten")]
    pub fps: f32,
    #[serde(default = "yes")]
    pub looped: bool,
    /// `(frame, name)`: a frame event, raised when the clip enters that frame (0-based).
    #[serde(default)]
    pub events: Vec<(u32, String)>,
    /// A cell size for this clip only (some packs mix sizes).
    #[serde(default)]
    pub cell: Option<(u32, u32)>,
}

fn ten() -> f32 {
    10.0
}
fn yes() -> bool {
    true
}

/// The file.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SheetDef {
    pub cell: (u32, u32),
    /// From the top left of a cell, in pixels; default the middle.
    #[serde(default)]
    pub pivot: Option<(f32, f32)>,
    #[serde(default)]
    pub dir: String,
    pub clips: Vec<ClipDef>,
}

/// A clip, ready: the image path is from the asset root.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub name: String,
    pub image: String,
    pub cell: UVec2,
    pub frames: u32,
    pub fps: f32,
    pub looped: bool,
    pub events: Vec<(u32, String)>,
}

/// A loaded `.sheet.ron`.
#[derive(Asset, TypePath, Clone, Debug, PartialEq)]
pub struct SpriteSheet {
    pub cell: UVec2,
    /// The pivot as a Bevy anchor (-0.5..0.5, y up).
    pub anchor: Vec2,
    pub clips: Vec<Clip>,
}

impl SpriteSheet {
    /// Parse the text of a sheet whose file is in `folder` (asset-root relative, `/`-separated, may be empty).
    pub fn parse(text: &str, folder: &str) -> Result<SpriteSheet, String> {
        let def: SheetDef = ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(text)
            .map_err(|e| e.to_string())?;
        if def.cell.0 == 0 || def.cell.1 == 0 {
            return Err("cell must be at least 1x1".into());
        }
        let cell = UVec2::new(def.cell.0, def.cell.1);
        let (px, py) = def.pivot.unwrap_or((cell.x as f32 / 2.0, cell.y as f32 / 2.0));
        let anchor = Vec2::new(px / cell.x as f32 - 0.5, 0.5 - py / cell.y as f32);
        let base = join(folder, &def.dir);
        let mut names = std::collections::HashSet::new();
        let mut clips = Vec::new();
        for c in def.clips {
            if !names.insert(c.name.clone()) {
                return Err(format!("clip `{}` is named twice", c.name));
            }
            if c.fps <= 0.0 {
                return Err(format!("clip `{}`: fps must be above 0", c.name));
            }
            let image = match c.image.strip_prefix('/') {
                Some(abs) => abs.to_string(),
                None => join(&base, &c.image),
            };
            let cell = c.cell.map(|(w, h)| UVec2::new(w.max(1), h.max(1))).unwrap_or(cell);
            clips.push(Clip { name: c.name, image, cell, frames: c.frames, fps: c.fps, looped: c.looped, events: c.events });
        }
        Ok(SpriteSheet { cell, anchor, clips })
    }

    pub fn clip(&self, name: &str) -> Option<&Clip> {
        self.clips.iter().find(|c| c.name == name)
    }
}

fn join(a: &str, b: &str) -> String {
    let s = match (a.is_empty(), b.is_empty()) {
        (true, _) => b.to_string(),
        (_, true) => a.to_string(),
        _ => format!("{}/{}", a.trim_end_matches('/'), b),
    };
    s.trim_end_matches('/').to_string()
}

/// Where a clip is: frame, time inside the frame, finished (one-shot clips stop on the last frame).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Playhead {
    pub frame: u32,
    pub clock: f32,
    pub done: bool,
}

impl Playhead {
    /// Move on by `dt` seconds at `fps`; returns the frames entered (for the events), in order.
    pub fn advance(&mut self, dt: f32, fps: f32, frames: u32, looped: bool) -> Vec<u32> {
        let mut entered = Vec::new();
        if self.done || frames == 0 || fps <= 0.0 {
            return entered;
        }
        self.clock += dt * fps;
        while self.clock >= 1.0 {
            self.clock -= 1.0;
            if self.frame + 1 < frames {
                self.frame += 1;
            } else if looped {
                self.frame = 0;
            } else {
                self.done = true;
                self.clock = 0.0;
                break;
            }
            entered.push(self.frame);
        }
        entered
    }
}

#[derive(Default, TypePath)]
pub struct SpriteSheetLoader;

#[derive(Debug)]
pub struct SheetError(pub String);
impl std::fmt::Display for SheetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for SheetError {}

impl AssetLoader for SpriteSheetLoader {
    type Asset = SpriteSheet;
    type Settings = ();
    type Error = SheetError;

    async fn load(&self, reader: &mut dyn Reader, _settings: &(), cx: &mut LoadContext<'_>) -> Result<SpriteSheet, SheetError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await.map_err(|e| SheetError(e.to_string()))?;
        let text = String::from_utf8(bytes).map_err(|e| SheetError(e.to_string()))?;
        let folder = cx.path().path().parent().map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
        SpriteSheet::parse(&text, &folder).map_err(|e| SheetError(format!("{}: {e}", cx.path())))
    }

    fn extensions(&self) -> &[&str] {
        &["sheet.ron"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: &str = r#"(
        cell: (100, 100), pivot: (50, 58), dir: "Soldier/",
        clips: [
            (name: "idle", image: "Soldier_Idle.png", fps: 8),
            (name: "attack", image: "Soldier_Attack01.png", fps: 12, looped: false, events: [(4, "hit")]),
            (name: "big", image: "/fx/boom.png", cell: (64, 64)),
        ],
    )"#;

    #[test]
    fn a_sheet_parses_with_paths_from_its_folder() {
        let s = SpriteSheet::parse(SHEET, "sprites").unwrap();
        assert_eq!(s.clip("idle").unwrap().image, "sprites/Soldier/Soldier_Idle.png");
        assert_eq!(s.clip("big").unwrap().image, "fx/boom.png");
        assert_eq!(s.clip("big").unwrap().cell, UVec2::new(64, 64));
        assert_eq!(s.clip("attack").unwrap().events, vec![(4, "hit".to_string())]);
        assert!(s.clip("idle").unwrap().looped && !s.clip("attack").unwrap().looped);
        // pivot (50, 58) of 100x100: centre in x, 8 px under the middle
        assert!((s.anchor - Vec2::new(0.0, -0.08)).length() < 1e-5);
    }

    #[test]
    fn bad_sheets_say_why() {
        assert!(SpriteSheet::parse("(cell: (0, 4), clips: [])", "").unwrap_err().contains("cell"));
        let twice = r#"(cell: (8, 8), clips: [(name: "a", image: "a.png"), (name: "a", image: "b.png")])"#;
        assert!(SpriteSheet::parse(twice, "").unwrap_err().contains("twice"));
    }

    #[test]
    fn a_looped_clip_wraps_and_a_one_shot_stops() {
        let mut p = Playhead::default();
        assert_eq!(p.advance(0.25, 10.0, 3, true), vec![1, 2]);
        assert_eq!(p.advance(0.1, 10.0, 3, true), vec![0]);
        let mut o = Playhead::default();
        assert_eq!(o.advance(1.0, 10.0, 3, false), vec![1, 2]);
        assert!(o.done && o.frame == 2);
        assert!(o.advance(1.0, 10.0, 3, false).is_empty());
    }
}
