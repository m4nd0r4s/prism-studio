//! `prism.sheets`: a runtime package. It adds
//!
//! * [`Sheet`], a small RGBA picture you draw on (rectangles, lines, text in a TTF, the ink stamp of a picture),
//! * [`Sheets`], a resource that keeps sheets by name, each with the `Image` a material can sample (filtered `nearest`), and
//! * the Gobo host module `sheet`.
pub mod draw;

use std::collections::HashMap;
use std::path::PathBuf;

pub use ab_glyph::FontArc;
use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy_gobo::{GoboRuntime, HostCtx};

pub use draw::{Sheet, hash, parse_colour};

/// A picture of the assets, read once: its size and RGBA bytes.
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

struct Entry {
    sheet: Sheet,
    handle: Handle<Image>,
    dirty: bool,
}

/// The sheets of a game by name, and what they need to draw: a font and the folder of the assets.
#[derive(Resource, Default)]
pub struct Sheets {
    pub font: Option<FontArc>,
    /// The folder `ink` reads its pictures from (the game's `assets`).
    pub root: PathBuf,
    /// How well the player writes (0 a wandering hand with blots, 1 steady) and draws (0 a shaking line, 1 clean with hatching): `hand` and `sketch` read them. Both start low.
    pub handwriting: f32,
    pub art: f32,
    /// The smallest size `hand` and `entry` write at on the sheets whose name starts with a prefix (`set_min_hand`): a page that is hard to read gets bigger letters.
    pub min_hand: Vec<(String, f32)>,
    items: HashMap<String, Entry>,
    pictures: HashMap<String, Picture>,
}

fn blank(sheet: &Sheet) -> Image {
    let mut image = Image::new(
        Extent3d { width: sheet.w, height: sheet.h, depth_or_array_layers: 1 },
        TextureDimension::D2,
        sheet.px.clone(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::nearest();
    image
}

impl Sheets {
    /// The size `hand` writes at on this sheet: the one asked for, or the floor of the sheet's prefix.
    pub fn hand_size(&self, name: &str, size: f32) -> f32 {
        self.min_hand.iter().filter(|(p, _)| name.starts_with(p.as_str())).fold(size, |s, (_, floor)| s.max(*floor))
    }

    /// The font every `text` uses (a TTF).
    pub fn set_font(&mut self, bytes: Vec<u8>) {
        self.font = FontArc::try_from_vec(bytes).ok();
    }

    /// A sheet of this name, empty (transparent) and of this size, to draw on (it uploads at the end of the frame). One of the same name is cleared; the `Image` handle stays the same.
    pub fn make(&mut self, images: &mut Assets<Image>, name: &str, w: u32, h: u32) -> &mut Sheet {
        let sheet = Sheet::new(w.clamp(1, 2048), h.clamp(1, 2048));
        match self.items.get_mut(name) {
            Some(entry) => {
                if let Some(mut image) = images.get_mut(&entry.handle) {
                    *image = blank(&sheet);
                }
                entry.sheet = sheet;
                entry.dirty = true;
            }
            None => {
                let handle = images.add(blank(&sheet));
                self.items.insert(name.to_string(), Entry { sheet, handle, dirty: true });
            }
        }
        &mut self.items.get_mut(name).unwrap().sheet
    }

    /// The sheet of this name, to draw on (it uploads at the end of the frame).
    pub fn sheet(&mut self, name: &str) -> Option<&mut Sheet> {
        let entry = self.items.get_mut(name)?;
        entry.dirty = true;
        Some(&mut entry.sheet)
    }

    /// The image of the sheet, for a material.
    pub fn handle(&self, name: &str) -> Option<Handle<Image>> {
        self.items.get(name).map(|e| e.handle.clone())
    }

    /// The size of a sheet.
    pub fn size(&self, name: &str) -> Option<(u32, u32)> {
        self.items.get(name).map(|e| (e.sheet.w, e.sheet.h))
    }

    /// A picture made in memory (a render of a model) under a name that `portrait` and `sketch` take as a path.
    pub fn set_picture(&mut self, name: &str, picture: Picture) {
        self.pictures.insert(name.to_string(), picture);
    }

    /// A picture of the assets (`ui/board/moss_boar.png`), read once.
    pub fn picture(&mut self, path: &str) -> Option<&Picture> {
        if !self.pictures.contains_key(path) {
            let bytes = std::fs::read(self.root.join(path)).ok()?;
            let image = Image::from_buffer(&bytes, ImageType::Extension("png"), CompressedImageFormats::NONE, true, ImageSampler::nearest(), RenderAssetUsages::default()).ok()?;
            let rgba = image.data.clone()?;
            self.pictures.insert(path.to_string(), Picture { w: image.width(), h: image.height(), rgba });
        }
        self.pictures.get(path)
    }
}

fn upload(mut sheets: ResMut<Sheets>, mut images: ResMut<Assets<Image>>) {
    for entry in sheets.items.values_mut().filter(|e| e.dirty) {
        entry.dirty = false;
        if let Some(mut image) = images.get_mut(&entry.handle) {
            image.data = Some(entry.sheet.px.clone());
        }
    }
}

/// The `sheet` module: what scripts can call. Colours are `#rrggbb` or `#rrggbbaa`.
pub struct SheetApi;
#[gobo::module(name = "sheet", ctx = HostCtx)]
impl SheetApi {
    /// A new transparent sheet of this size (it clears one of the same name).
    pub fn new(ctx: &mut HostCtx, name: String, width: i64, height: i64) {
        let world = ctx.world();
        world.resource_scope(|world, mut sheets: Mut<Sheets>| {
            let mut images = world.resource_mut::<Assets<Image>>();
            sheets.make(&mut images, &name, width.max(1) as u32, height.max(1) as u32);
        });
    }
    /// Covers the whole sheet with a colour.
    pub fn fill(ctx: &mut HostCtx, name: String, colour: String) {
        if let Some(mut sheets) = ctx.world().get_resource_mut::<Sheets>()
            && let Some(sheet) = sheets.sheet(&name)
        {
            sheet.fill(parse_colour(&colour));
        }
    }
    /// A filled rectangle.
    pub fn rect(ctx: &mut HostCtx, name: String, x: i64, y: i64, width: i64, height: i64, colour: String) {
        if let Some(mut sheets) = ctx.world().get_resource_mut::<Sheets>()
            && let Some(sheet) = sheets.sheet(&name)
        {
            sheet.rect(x as i32, y as i32, width as i32, height as i32, parse_colour(&colour));
        }
    }
    /// A line one pixel thick.
    pub fn line(ctx: &mut HostCtx, name: String, x0: i64, y0: i64, x1: i64, y1: i64, colour: String) {
        if let Some(mut sheets) = ctx.world().get_resource_mut::<Sheets>()
            && let Some(sheet) = sheets.sheet(&name)
        {
            sheet.line(x0 as i32, y0 as i32, x1 as i32, y1 as i32, parse_colour(&colour));
        }
    }
    /// A stroke of a pen from one point to another, `width` pixels thick with a round nib, shaking as much as the handwriting does (`set_handwriting`).
    pub fn stroke(ctx: &mut HostCtx, name: String, x0: f64, y0: f64, x1: f64, y1: f64, width: f64, colour: String) {
        if let Some(mut sheets) = ctx.world().get_resource_mut::<Sheets>() {
            let shake = 1.0 - sheets.handwriting;
            if let Some(sheet) = sheets.sheet(&name) {
                sheet.stroke(x0 as f32, y0 as f32, x1 as f32, y1 as f32, width as f32, parse_colour(&colour), shake);
            }
        }
    }
    /// Strokes given as text (strokes split by `;`, points `x,y` split by spaces, as `runes::pad_dump` makes them) drawn with the pen: a point (px, py) lands at (x + px * scale, y + py * scale).
    pub fn path(ctx: &mut HostCtx, name: String, text: String, x: f64, y: f64, scale: f64, width: f64, colour: String) {
        if let Some(mut sheets) = ctx.world().get_resource_mut::<Sheets>() {
            let shake = 1.0 - sheets.handwriting;
            if let Some(sheet) = sheets.sheet(&name) {
                sheet.path(&text, x as f32, y as f32, scale as f32, width as f32, parse_colour(&colour), shake);
            }
        }
    }
    /// Writes text in the font of the game, wrapped at `wrap` pixels (0: no wrap), the top left of the first line at (x, y). Gives the y just under the last line.
    pub fn text(ctx: &mut HostCtx, name: String, text: String, x: i64, y: i64, size: f64, colour: String, wrap: i64) -> i64 {
        let mut sheets = ctx.world().resource_mut::<Sheets>();
        let Some(font) = sheets.font.clone() else { return y };
        match sheets.sheet(&name) {
            Some(sheet) => sheet.text(&font, &text, x as i32, y as i32, size as f32, parse_colour(&colour), wrap as i32) as i64,
            None => y,
        }
    }
    /// How wide this text is, in pixels, on one line.
    pub fn text_width(ctx: &mut HostCtx, text: String, size: f64) -> i64 {
        let sheets = ctx.world().resource::<Sheets>();
        sheets.font.as_ref().map_or(0, |f| draw::text_width(f, &text, size as f32)) as i64
    }
    /// Writes text by hand: the same as `text`, with a baseline that wanders and now and then a blot of ink, the less so the better the handwriting (`set_handwriting`). Always legible.
    pub fn hand(ctx: &mut HostCtx, name: String, text: String, x: i64, y: i64, size: f64, colour: String, wrap: i64) -> i64 {
        let mut sheets = ctx.world().resource_mut::<Sheets>();
        let Some(font) = sheets.font.clone() else { return y };
        let quality = sheets.handwriting;
        let size = sheets.hand_size(&name, size as f32);
        match sheets.sheet(&name) {
            Some(sheet) => sheet.hand(&font, &text, x as i32, y as i32, size, parse_colour(&colour), wrap as i32, quality) as i64,
            None => y,
        }
    }
    /// The start of an entry (a name, a title): written by hand like `hand`, and from handwriting 0.7 it starts with a red capital (the rubric). From 0.6 the pen is a broad nib (thick up and down, thin across), from 0.85 lines end with a small swash.
    pub fn entry(ctx: &mut HostCtx, name: String, text: String, x: i64, y: i64, size: f64, colour: String, wrap: i64) -> i64 {
        let mut sheets = ctx.world().resource_mut::<Sheets>();
        let Some(font) = sheets.font.clone() else { return y };
        let quality = sheets.handwriting;
        let size = sheets.hand_size(&name, size as f32);
        match sheets.sheet(&name) {
            Some(sheet) => sheet.entry(&font, &text, x as i32, y as i32, size, parse_colour(&colour), wrap as i32, quality) as i64,
            None => y,
        }
    }
    /// The smallest size `hand` and `entry` write at on the sheets whose name starts with `prefix` (0 takes the floor away): the pages of a book that is hard to read.
    pub fn set_min_hand(ctx: &mut HostCtx, prefix: String, size: f64) {
        let mut sheets = ctx.world().resource_mut::<Sheets>();
        sheets.min_hand.retain(|(p, _)| *p != prefix);
        if size > 0.0 {
            sheets.min_hand.push((prefix, size as f32));
        }
    }
    /// How well the hand writes, 0 to 1 (0.2 at first).
    pub fn set_handwriting(ctx: &mut HostCtx, quality: f64) {
        ctx.world().resource_mut::<Sheets>().handwriting = quality.clamp(0.0, 1.0) as f32;
    }
    pub fn handwriting(ctx: &mut HostCtx) -> f64 {
        f64::from(ctx.world().resource::<Sheets>().handwriting)
    }
    /// Like `ink`, drawn by a hand with the art it has (`set_art`): shaky when low, clean and hatched when high.
    pub fn sketch(ctx: &mut HostCtx, name: String, path: String, x: i64, y: i64, width: i64, height: i64, colour: String) {
        let mut sheets = ctx.world().resource_mut::<Sheets>();
        let art = sheets.art;
        let Some(picture) = sheets.picture(&path).map(|p| Picture { w: p.w, h: p.h, rgba: p.rgba.clone() }) else { return };
        if let Some(sheet) = sheets.sheet(&name) {
            sheet.sketch(&picture, x as i32, y as i32, width as i32, height as i32, parse_colour(&colour), art);
        }
    }
    /// How well the hand draws, 0 to 1 (0.2 at first).
    pub fn set_art(ctx: &mut HostCtx, quality: f64) {
        ctx.world().resource_mut::<Sheets>().art = quality.clamp(0.0, 1.0) as f32;
    }
    pub fn art(ctx: &mut HostCtx) -> f64 {
        f64::from(ctx.world().resource::<Sheets>().art)
    }
    /// The decoration of a page of this size (`right`: it lies right of the spine), as much as the art allows: nothing under 0.4, then a curl of ink at the foot, a vine, and from 0.85 a page worked all over.
    pub fn decorate(ctx: &mut HostCtx, name: String, x: i64, y: i64, width: i64, height: i64, colour: String, right: bool) {
        let mut sheets = ctx.world().resource_mut::<Sheets>();
        let art = sheets.art;
        if let Some(sheet) = sheets.sheet(&name) {
            sheet.decorate(x as i32, y as i32, width as i32, height as i32, parse_colour(&colour), art, right);
        }
    }
    /// A heading as the writer's hand makes it (written by hand, an illuminated first letter and a wavy rule when the art is high). Gives the y under its rule.
    pub fn heading(ctx: &mut HostCtx, name: String, text: String, x: i64, y: i64, size: f64, colour: String) -> i64 {
        let mut sheets = ctx.world().resource_mut::<Sheets>();
        let Some(font) = sheets.font.clone() else { return y };
        let (art, quality) = (sheets.art, sheets.handwriting);
        match sheets.sheet(&name) {
            Some(sheet) => sheet.heading(&font, &text, x as i32, y as i32, size as f32, parse_colour(&colour), art, quality) as i64,
            None => y,
        }
    }
    /// A drawing from a real portrait of the assets (a picture with colour and a clear background): outline and hatching by the shade, a light wash of colour when the art is high.
    /// False, and nothing drawn, when the art is too low (below 0.35) or there is no picture: draw a `sketch` of a woodcut instead.
    pub fn portrait(ctx: &mut HostCtx, name: String, path: String, x: i64, y: i64, width: i64, height: i64, colour: String) -> bool {
        let mut sheets = ctx.world().resource_mut::<Sheets>();
        let art = sheets.art;
        if art < 0.35 {
            return false;
        }
        let Some(picture) = sheets.picture(&path).map(|p| Picture { w: p.w, h: p.h, rgba: p.rgba.clone() }) else { return false };
        match sheets.sheet(&name) {
            Some(sheet) => sheet.portrait(&picture, x as i32, y as i32, width as i32, height as i32, parse_colour(&colour), art),
            None => false,
        }
    }
    /// A weak point the player has found, marked on a drawing: a red ring at (x, y), a line to (lx, ly) and its name written there by hand.
    pub fn weak(ctx: &mut HostCtx, name: String, x: i64, y: i64, lx: i64, ly: i64, label: String, colour: String) {
        let mut sheets = ctx.world().resource_mut::<Sheets>();
        let Some(font) = sheets.font.clone() else { return };
        let quality = sheets.handwriting;
        if let Some(sheet) = sheets.sheet(&name) {
            sheet.weak(&font, x as i32, y as i32, lx as i32, ly as i32, &label, parse_colour(&colour), quality);
        }
    }
    /// Stamps a picture of the assets as ink: dark parts are solid, middle ones dither, light ones and the empty are left alone, and the edge is outlined.
    pub fn ink(ctx: &mut HostCtx, name: String, path: String, x: i64, y: i64, width: i64, height: i64, colour: String) {
        let mut sheets = ctx.world().resource_mut::<Sheets>();
        let Some(picture) = sheets.picture(&path).map(|p| Picture { w: p.w, h: p.h, rgba: p.rgba.clone() }) else { return };
        if let Some(sheet) = sheets.sheet(&name) {
            sheet.ink(&picture, x as i32, y as i32, width as i32, height as i32, parse_colour(&colour));
        }
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.sheets: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(SheetApi::module());
        app.insert_resource(Sheets { handwriting: 0.2, art: 0.2, ..default() }).add_systems(PostUpdate, upload);
    }
}

/// The text of `scripts/host.goboi`: the interface of `sheet` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.sheets (made by `cargo test` in crate/): the sheet module.\n{}", SheetApi::module().goboi())
}
