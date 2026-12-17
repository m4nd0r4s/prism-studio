//! Drawing on a [`Sheet`]: whole pixels only, no smoothing.
use ab_glyph::{Font, FontArc, PxScale, ScaleFont};

use crate::Picture;

/// A number from 0 to 1 that depends only on its inputs: the same sheet is drawn the same way every time.
pub fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h & 0xFFFF) as f32 / 65535.0
}

/// `#rrggbb` or `#rrggbbaa` (the `#` is optional) as sRGB bytes. Anything else is magenta.
pub fn parse_colour(text: &str) -> [u8; 4] {
    let t = text.trim_start_matches('#');
    let byte = |i: usize| t.get(i..i + 2).and_then(|b| u8::from_str_radix(b, 16).ok());
    match (t.len(), byte(0), byte(2), byte(4)) {
        (6, Some(r), Some(g), Some(b)) => [r, g, b, 255],
        (8, Some(r), Some(g), Some(b)) => [r, g, b, byte(6).unwrap_or(255)],
        _ => [255, 0, 255, 255],
    }
}

/// A picture of `w` by `h` pixels, RGBA, sRGB bytes. (0, 0) is the top left.
#[derive(Clone)]
pub struct Sheet {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

impl Sheet {
    pub fn new(w: u32, h: u32) -> Sheet {
        Sheet { w, h, px: vec![0; (w * h * 4) as usize] }
    }

    pub fn get(&self, x: i32, y: i32) -> [u8; 4] {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return [0; 4];
        }
        let at = ((y as u32 * self.w + x as u32) * 4) as usize;
        self.px[at..at + 4].try_into().unwrap()
    }

    /// Sets a pixel as it is.
    pub fn set(&mut self, x: i32, y: i32, c: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let at = ((y as u32 * self.w + x as u32) * 4) as usize;
        self.px[at..at + 4].copy_from_slice(&c);
    }

    /// Draws a pixel over what is there: a half-clear colour mixes, the sheet keeps the most of the two alphas.
    pub fn put(&mut self, x: i32, y: i32, c: [u8; 4]) {
        if c[3] == 255 {
            return self.set(x, y, c);
        }
        let d = self.get(x, y);
        if c[3] == 0 {
            return;
        }
        let k = c[3] as f32 / 255.0;
        let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k).round() as u8;
        let rgb = if d[3] == 0 { [c[0], c[1], c[2]] } else { [mix(d[0], c[0]), mix(d[1], c[1]), mix(d[2], c[2])] };
        self.set(x, y, [rgb[0], rgb[1], rgb[2], d[3].max(c[3])]);
    }

    pub fn fill(&mut self, c: [u8; 4]) {
        for p in self.px.chunks_exact_mut(4) {
            p.copy_from_slice(&c);
        }
    }

    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 4]) {
        for j in y..y + h {
            for i in x..x + w {
                self.put(i, j, c);
            }
        }
    }

    /// A line of single pixels (Bresenham).
    pub fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: [u8; 4]) {
        let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
        let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
        let (mut x, mut y, mut e) = (x0, y0, dx + dy);
        loop {
            self.put(x, y, c);
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * e;
            if e2 >= dy {
                e += dy;
                x += sx;
            }
            if e2 <= dx {
                e += dx;
                y += sy;
            }
        }
    }

    /// Text with its top left at (x, y), wrapped at `wrap` pixels (0: never). Every glyph is cut to whole pixels, and now and then one sits a pixel high or low, as if lettered by hand;
    /// where the ink is thick it runs a little into the paper under it. Gives the y under the last line.
    pub fn text(&mut self, font: &FontArc, text: &str, x: i32, y: i32, size: f32, c: [u8; 4], wrap: i32) -> i32 {
        let scaled = font.as_scaled(PxScale::from(size));
        let line = scaled.height().round() as i32 + 1;
        let mut pen_y = y;
        for paragraph in text.split('\n') {
            let mut pen_x = 0.0f32;
            let words: Vec<&str> = paragraph.split(' ').collect();
            for (i, word) in words.iter().enumerate() {
                let width = word_width(font, word, size);
                let space = scaled.h_advance(font.glyph_id(' '));
                if wrap > 0 && pen_x > 0.0 && pen_x + width > wrap as f32 {
                    pen_x = 0.0;
                    pen_y += line;
                }
                pen_x = self.word(font, word, x as f32 + pen_x, pen_y, size, c, x as f32) - x as f32;
                if i + 1 < words.len() {
                    pen_x += space;
                }
            }
            pen_y += line;
        }
        pen_y
    }

    fn word(&mut self, font: &FontArc, word: &str, x: f32, y: i32, size: f32, c: [u8; 4], seed_x: f32) -> f32 {
        let scaled = font.as_scaled(PxScale::from(size));
        let ascent = scaled.ascent();
        let mut pen = x.round();
        let mut last = None;
        for (n, ch) in word.chars().enumerate() {
            let id = font.glyph_id(ch);
            if let Some(l) = last {
                pen += scaled.kern(l, id);
            }
            last = Some(id);
            let jitter = if hash(pen as i32, y, n as u32 + seed_x as u32) < 0.12 { 1 } else { 0 };
            let glyph = id.with_scale_and_position(PxScale::from(size), ab_glyph::point(pen.round(), ascent));
            if let Some(outline) = font.outline_glyph(glyph) {
                let b = outline.px_bounds();
                outline.draw(|gx, gy, cover| {
                    if cover > 0.45 {
                        let (px, py) = (b.min.x as i32 + gx as i32, y + b.min.y as i32 + gy as i32 + jitter);
                        self.put(px, py, c);
                        if hash(px, py, 7) < 0.22 && self.get(px, py + 1)[3] > 0 && self.get(px, py + 1)[0..3] != c[0..3] {
                            let soft = [c[0], c[1], c[2], (c[3] as f32 * 0.38) as u8];
                            self.put(px, py + 1, soft);
                        }
                    }
                });
            }
            pen += scaled.h_advance(id);
        }
        pen
    }

    /// Stamps a picture as ink: light and empty parts leave the paper bare, middle tones dither, dark ones are solid, the outline is always drawn.
    pub fn ink(&mut self, p: &Picture, x: i32, y: i32, w: i32, h: i32, c: [u8; 4]) {
        if w <= 0 || h <= 0 {
            return;
        }
        // the tone and the cover of each cell of the stamp, from the pixels of the picture it covers
        let cell = |i: i32, j: i32| -> (f32, f32) {
            let (x0, x1) = ((i * p.w as i32 / w).max(0), (((i + 1) * p.w as i32 + w - 1) / w).min(p.w as i32));
            let (y0, y1) = ((j * p.h as i32 / h).max(0), (((j + 1) * p.h as i32 + h - 1) / h).min(p.h as i32));
            let (mut tone, mut cover, mut n) = (0.0, 0.0, 0.0);
            for v in y0..y1 {
                for u in x0..x1 {
                    let at = ((v as u32 * p.w + u as u32) * 4) as usize;
                    let a = p.rgba[at + 3] as f32 / 255.0;
                    tone += (0.3 * p.rgba[at] as f32 + 0.59 * p.rgba[at + 1] as f32 + 0.11 * p.rgba[at + 2] as f32) / 255.0 * a;
                    cover += a;
                    n += 1.0;
                }
            }
            if n == 0.0 || cover < 0.01 { (0.0, 0.0) } else { (tone / cover, cover / n) }
        };
        let cells: Vec<(f32, f32)> = (0..h).flat_map(|j| (0..w).map(move |i| (i, j))).map(|(i, j)| cell(i, j)).collect();
        let at = |i: i32, j: i32| if i < 0 || j < 0 || i >= w || j >= h { (0.0, 0.0) } else { cells[(j * w + i) as usize] };
        let (lo, hi) = cells.iter().filter(|c| c.1 >= 0.5).fold((1.0f32, 0.0f32), |(lo, hi), c| (lo.min(c.0), hi.max(c.0)));
        let span = (hi - lo).max(0.05);
        for j in 0..h {
            for i in 0..w {
                let (tone, cover) = at(i, j);
                let edge = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(a, b)| at(i + a, j + b).1 < 0.5);
                if cover < 0.5 {
                    continue;
                }
                let dark = 1.0 - (tone - lo) / span;
                let ink = edge || dark > 0.62 || (dark > 0.4 && (i + j) % 2 == 0) || (dark > 0.24 && i % 2 == 0 && j % 2 == 0);
                if ink {
                    self.put(x + i, y + j, c);
                }
            }
        }
    }
}

fn word_width(font: &FontArc, word: &str, size: f32) -> f32 {
    let scaled = font.as_scaled(PxScale::from(size));
    let mut width = 0.0;
    let mut last = None;
    for ch in word.chars() {
        let id = font.glyph_id(ch);
        if let Some(l) = last {
            width += scaled.kern(l, id);
        }
        last = Some(id);
        width += scaled.h_advance(id);
    }
    width
}

/// The width of a text on one line, in pixels.
pub fn text_width(font: &FontArc, text: &str, size: f32) -> i32 {
    word_width(font, text, size).round() as i32
}
