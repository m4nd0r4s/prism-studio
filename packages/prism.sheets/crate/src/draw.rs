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

    /// A stroke of a pen: a line `width` pixels thick with a round nib, a little thinner at its ends. `shake` (0 a steady hand, 1 a trembling one) moves it off the straight by a fraction of a pixel.
    pub fn stroke(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: [u8; 4], shake: f32) {
        let length = (x1 - x0).hypot(y1 - y0);
        let steps = (length * 2.0).ceil().max(1.0) as i32;
        let radius = (width / 2.0).max(0.5);
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let seed = ((x0 * 7.0 + y0 * 13.0) as i32).wrapping_add(i);
            let wobble = (hash(seed, seed ^ 0x5bd1, 17) - 0.5) * shake * 0.9;
            let (x, y) = (x0 + (x1 - x0) * t + wobble, y0 + (y1 - y0) * t - wobble);
            let r = radius * (0.85 + 0.15 * hash(seed, 3, 29));
            let (lo_x, hi_x, lo_y, hi_y) = ((x - r).floor() as i32, (x + r).ceil() as i32, (y - r).floor() as i32, (y + r).ceil() as i32);
            for j in lo_y..=hi_y {
                for k in lo_x..=hi_x {
                    let d = ((k as f32 + 0.5) - x).hypot((j as f32 + 0.5) - y);
                    if d <= r {
                        self.set(k, j, c);
                    }
                }
            }
        }
    }

    /// Strokes given as text (strokes split by `;`, points `x,y` split by spaces), drawn with the pen: a point (px, py) lands at (x + px * scale, y + py * scale).
    pub fn path(&mut self, text: &str, x: f32, y: f32, scale: f32, width: f32, c: [u8; 4], shake: f32) {
        for stroke in text.split(';') {
            let points: Vec<(f32, f32)> = stroke
                .split_whitespace()
                .filter_map(|p| {
                    let (a, b) = p.split_once(',')?;
                    Some((x + a.parse::<f32>().ok()? * scale, y + b.parse::<f32>().ok()? * scale))
                })
                .collect();
            match points.as_slice() {
                [] => {}
                [only] => self.stroke(only.0, only.1, only.0, only.1, width, c, shake),
                _ => {
                    for pair in points.windows(2) {
                        self.stroke(pair[0].0, pair[0].1, pair[1].0, pair[1].1, width, c, shake);
                    }
                }
            }
        }
    }

    /// Text with its top left at (x, y), wrapped at `wrap` pixels (0: never). Every glyph is cut to whole pixels, and now and then one sits a pixel high or low, as if lettered by hand;
    /// where the ink is thick it runs a little into the paper under it. Gives the y under the last line.
    pub fn text(&mut self, font: &FontArc, text: &str, x: i32, y: i32, size: f32, c: [u8; 4], wrap: i32) -> i32 {
        self.text_with(font, text, x, y, size, c, wrap, None, false)
    }

    /// The same text written by hand: `quality` from 0 (a baseline that wanders, letters that sit a pixel or two high or low, now and then a blot of ink) to 1 (steady, no blots).
    /// The words stay legible at every quality: the wander is a pixel or two, never a letter off its line.
    pub fn hand(&mut self, font: &FontArc, text: &str, x: i32, y: i32, size: f32, c: [u8; 4], wrap: i32, quality: f32) -> i32 {
        self.text_with(font, text, x, y, size, c, wrap, Some(quality.clamp(0.0, 1.0)), false)
    }

    /// The start of an entry (a name, a title, the first line of a note): written by hand like `hand`, and a good hand (0.7 and up) starts it with a red capital, the rubric.
    pub fn entry(&mut self, font: &FontArc, text: &str, x: i32, y: i32, size: f32, c: [u8; 4], wrap: i32, quality: f32) -> i32 {
        self.text_with(font, text, x, y, size, c, wrap, Some(quality.clamp(0.0, 1.0)), true)
    }

    /// A small flourish at the end of a line: a hook that rises and falls (a good hand only).
    fn swash(&mut self, x: i32, base: i32, c: [u8; 4]) {
        for (dx, dy) in [(0, 0), (1, -1), (2, -2), (3, -2), (4, -1), (5, 0), (6, 0), (7, -1)] {
            self.put(x + dx, base + dy, c);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn text_with(&mut self, font: &FontArc, text: &str, x: i32, y: i32, size: f32, c: [u8; 4], wrap: i32, hand: Option<f32>, rubric: bool) -> i32 {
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
                    if hand.is_some_and(|q| q >= 0.85) {
                        self.swash(x + pen_x as i32 + 2, pen_y + scaled.ascent() as i32, c);
                    }
                    pen_x = 0.0;
                    pen_y += line;
                }
                let before = pen_x;
                let red = if rubric && i == 0 && hand.is_some_and(|q| q >= 0.7) { Some(parse_colour("#8a1e10")) } else { None };
                pen_x = self.word(font, word, x as f32 + pen_x, pen_y, size, c, x as f32, hand, red) - x as f32;
                if let Some(q) = hand {
                    self.blot(x + pen_x as i32, pen_y + line - 3, c, q, (word.len() as i32) * 31 + before as i32 + pen_y);
                }
                if i + 1 < words.len() {
                    pen_x += space;
                }
            }
            if hand.is_some_and(|q| q >= 0.85) && pen_x > 0.0 {
                self.swash(x + pen_x as i32 + 3, pen_y + scaled.ascent() as i32, c);
            }
            pen_y += line;
        }
        pen_y
    }

    fn word(&mut self, font: &FontArc, word: &str, x: f32, y: i32, size: f32, c: [u8; 4], seed_x: f32, hand: Option<f32>, capital: Option<[u8; 4]>) -> f32 {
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
            let mut jitter = if hash(pen as i32, y, n as u32 + seed_x as u32) < 0.12 { 1 } else { 0 };
            if let Some(q) = hand {
                // a hand that has not learnt to write: the baseline drifts like a slow wave, and each letter sits a little off it
                let slack = (1.0 - q) * 1.7;
                let wave = ((pen - seed_x) * 0.05 + seed_x * 0.37 + y as f32 * 0.21).sin() * slack * 0.7;
                let noise = (hash(pen as i32, y, 91 + n as u32) - 0.5) * 2.0 * slack * 0.8;
                jitter = (wave + noise).round() as i32;
            }
            let glyph = id.with_scale_and_position(PxScale::from(size), ab_glyph::point(pen.round(), ascent));
            if let Some(outline) = font.outline_glyph(glyph) {
                let b = outline.px_bounds();
                // a good hand holds a broad nib: the strokes that go up and down are thick, the ones across stay thin
                let broad = hand.is_some_and(|q| q >= 0.6);
                let ink = if n == 0 { capital.unwrap_or(c) } else { c };
                outline.draw(|gx, gy, cover| {
                    if cover > 0.45 {
                        let (px, py) = (b.min.x as i32 + gx as i32, y + b.min.y as i32 + gy as i32 + jitter);
                        self.put(px, py, ink);
                        if broad {
                            self.put(px + 1, py, ink);
                        }
                        let c = ink;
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

    /// A drop of ink that fell off the pen: a few dithered dots, rare, more of them the worse the hand. Never over the writing: it lands in the line gap.
    fn blot(&mut self, x: i32, y: i32, c: [u8; 4], quality: f32, seed: i32) {
        if hash(seed, y, 77) >= 0.045 * (1.0 - quality) {
            return;
        }
        let r = 1 + (hash(seed, x, 78) * 2.0) as i32;
        for dy in -r..=r {
            for dx in -r..=r {
                let d = ((dx * dx + dy * dy) as f32).sqrt();
                if d <= r as f32 + 0.3 && (d < r as f32 - 0.4 || hash(x + dx, y + dy, 79) < 0.6) {
                    self.put(x + dx, y + dy, [c[0], c[1], c[2], (c[3] as f32 * 0.82) as u8]);
                }
            }
        }
    }

    /// The decoration of a page, as much as the art allows (the page is `w` by `h` texels at (x, y), `right` says which side of the spine it is on):
    /// from 0.4 a curl of ink at each foot, from 0.7 a vine along the outer margin, from 0.85 a page worked all over: a double red and gold frame, rosettes in the corners,
    /// a band of leaves at the foot, a vine with flowers, and a small drawing in the margin. The art is drawn in blocks of 2 by 2 texels, like the mockup's pixels.
    pub fn decorate(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 4], art: f32, right: bool) {
        if art < 0.4 {
            return;
        }
        let (pw, ph) = (w / 2, h / 2);
        let (gold, green, blue, ink) = (parse_colour("#c89828"), parse_colour("#4a6a2a"), parse_colour("#2a4a7a"), parse_colour("#3a2414"));
        let d = |s: &mut Sheet, px: i32, py: i32, col: [u8; 4]| s.rect(x + px * 2, y + py * 2, 2, 2, col);
        let bar = |s: &mut Sheet, px: i32, py: i32, pw: i32, ph: i32, col: [u8; 4]| s.rect(x + px * 2, y + py * 2, pw * 2, ph * 2, col);
        for (k, px) in [3, pw - 12].into_iter().enumerate() {
            let py = ph - 12;
            for i in 0..8 {
                d(self, px + i, py + ((i as f32 / 2.0).sin() * 2.0).round() as i32, c);
            }
            d(self, px + if k == 1 { 0 } else { 8 }, py - 2, gold);
        }
        if art > 0.7 {
            let bx = if right { pw - 4 } else { 2 };
            for py in 20..ph - 14 {
                d(self, bx + ((py as f32 / 5.0).sin()).round() as i32, py, green);
                if py % 9 == 0 {
                    d(self, bx + 2, py, green);
                    d(self, bx + 3, py - 1, green);
                    d(self, bx - 1, py + 1, c);
                }
                if py % 18 == 4 {
                    d(self, bx, py, gold);
                }
            }
        }
        if art > 0.85 {
            let (x0, x1) = if right { (3, pw - 3) } else { (1, pw - 5) };
            bar(self, x0, 1, x1 - x0, 1, c);
            bar(self, x0, ph - 3, x1 - x0, 1, c);
            bar(self, x0, 1, 1, ph - 3, c);
            bar(self, x1, 1, 1, ph - 3, c);
            bar(self, x0 + 2, 3, x1 - x0 - 4, 1, gold);
            bar(self, x0 + 2, ph - 5, x1 - x0 - 4, 1, gold);
            bar(self, x0 + 2, 3, 1, ph - 7, gold);
            bar(self, x1 - 2, 3, 1, ph - 7, gold);
            for (cx, cy) in [(x0, 1), (x1, 1), (x0, ph - 3), (x1, ph - 3)] {
                bar(self, cx - 2, cy - 1, 5, 3, blue);
                bar(self, cx - 1, cy - 2, 3, 5, blue);
                d(self, cx, cy, gold);
            }
            let mut fx = x0 + 6;
            while fx < x1 - 4 {
                d(self, fx, ph - 4, green);
                d(self, fx + 1, ph - 5, green);
                d(self, fx + 3, ph - 4, c);
                d(self, fx + 2, ph - 6, green);
                fx += 7;
            }
            let vx = if right { x1 - 1 } else { x0 + 1 };
            let mut vy = 8;
            while vy < ph - 8 {
                bar(self, vx - 1, vy, 3, 3, c);
                d(self, vx, vy + 1, gold);
                d(self, vx + if right { -2 } else { 2 }, vy + 4, green);
                d(self, vx + if right { -3 } else { 3 }, vy + 5, green);
                vy += 11;
            }
            let (mx, my) = (if right { pw - 26 } else { 12 }, ph - 24);
            for (a, b) in [(0, 2), (1, 1), (2, 1), (3, 2), (4, 1), (5, 1), (6, 2), (3, 3)] {
                d(self, mx + a, my + b, ink);
            }
            bar(self, mx + 12, my - 2, 3, 7, parse_colour("#efe4c4"));
            d(self, mx + 13, my - 3, parse_colour("#e8a030"));
            d(self, mx + 13, my - 4, parse_colour("#ffd060"));
        }
    }

    /// A heading in the hand of the writer: a plain red word with a faint rule at low art; from 0.6 its first letter is an illuminated initial (a red block with a gold frame),
    /// and the rule under it is a wavy line with an arrow at its end. Gives the y under the rule.
    #[allow(clippy::too_many_arguments)]
    pub fn heading(&mut self, font: &FontArc, text: &str, x: i32, y: i32, size: f32, c: [u8; 4], art: f32, quality: f32) -> i32 {
        let mut chars = text.chars();
        let (first, rest) = (chars.next().map(String::from).unwrap_or_default(), chars.as_str().to_string());
        let width;
        if art > 0.6 && !first.is_empty() {
            let (gold, cream) = (parse_colour("#d8a830"), parse_colour("#f8e8c0"));
            let (bx, by, bw, bh) = (x - 2, y - 2, 26, 30);
            self.rect(bx, by, bw, bh, c);
            self.rect(bx, by, bw, 2, gold);
            self.rect(bx, by + bh - 2, bw, 2, gold);
            self.rect(bx, by, 2, bh, gold);
            self.rect(bx + bw - 2, by, 2, bh, gold);
            for i in 0..4 {
                self.rect(bx + 3 + i * 6, by + 4 + (i % 2) * 18, 2, 2, gold);
            }
            if art > 0.85 {
                for k in 0..10 {
                    self.rect(bx + bw + k * 2, by + ((k as f32 / 2.0).sin() * 3.0).round() as i32, 2, 2, parse_colour("#4a6a2a"));
                    if k % 3 == 0 {
                        self.rect(bx + bw + k * 2, by - 2, 2, 2, c);
                    }
                }
            }
            self.text(font, &first, x + 3, y - 1, size * 1.1, cream, 0);
            self.hand(font, &rest, x + 30, y, size, c, 0, quality);
            width = 30 + text_width(font, &rest, size) + 8;
        } else {
            self.hand(font, text, x, y, size, c, 0, quality);
            width = text_width(font, text, size) + 4;
        }
        let ry = y + 32;
        if art > 0.3 {
            for i in 0..width + 12 {
                self.rect(x + i, ry + ((i as f32 / 6.0).sin() * 2.4 * art).round() as i32, 1, 2, c);
            }
            if art > 0.5 {
                for (dx, dy) in [(0, 0), (1, -2), (1, 2), (3, -2), (3, 2)] {
                    self.rect(x + width + 14 + dx, ry + dy, 2, 2, c);
                }
            }
        } else {
            for i in 0..width {
                let drop = i32::from(hash(i, y, 55) < (1.0 - quality) * 0.3);
                self.put(x + i, ry + drop, [c[0], c[1], c[2], (c[3] as f32 * 0.6) as u8]);
            }
        }
        ry + 8
    }

    /// A drawing from a real portrait (a picture with colour and a clear background): ink for its outline and its darks, as hatching by the shade, the more art the cleaner and the denser;
    /// from 0.82 the lights keep a light wash of its own colours over the paper. It takes the whole box `w` by `h`. False when the art is too low to draw from a portrait (below 0.35).
    #[allow(clippy::too_many_arguments)]
    pub fn portrait(&mut self, p: &Picture, x: i32, y: i32, w: i32, h: i32, c: [u8; 4], art: f32) -> bool {
        if art < 0.35 || w <= 0 || h <= 0 {
            return false;
        }
        // the portrait taken down to the size of the drawing, by the mean of what each texel covers
        let mut grid = vec![[0.0f32; 4]; (w * h) as usize];
        for j in 0..h {
            for i in 0..w {
                let (x0, x1) = ((i * p.w as i32 / w).max(0), (((i + 1) * p.w as i32 + w - 1) / w).min(p.w as i32));
                let (y0, y1) = ((j * p.h as i32 / h).max(0), (((j + 1) * p.h as i32 + h - 1) / h).min(p.h as i32));
                let (mut sum, mut a, mut n) = ([0.0f32; 3], 0.0f32, 0.0f32);
                for v in y0..y1 {
                    for u in x0..x1 {
                        let at = ((v as u32 * p.w + u as u32) * 4) as usize;
                        let al = f32::from(p.rgba[at + 3]) / 255.0;
                        for k in 0..3 {
                            sum[k] += f32::from(p.rgba[at + k]) * al;
                        }
                        a += al;
                        n += 1.0;
                    }
                }
                if n > 0.0 && a > 0.0 {
                    grid[(j * w + i) as usize] = [sum[0] / a, sum[1] / a, sum[2] / a, a / n];
                }
            }
        }
        let alpha = |i: i32, j: i32| if i < 0 || j < 0 || i >= w || j >= h { 0.0 } else { grid[(j * w + i) as usize][3] };
        let light = |i: i32, j: i32| {
            let g = grid[(j.clamp(0, h - 1) * w + i.clamp(0, w - 1)) as usize];
            (0.3 * g[0] + 0.59 * g[1] + 0.11 * g[2]) / 255.0
        };
        let paper = [232.0f32, 214.0, 164.0];
        for j in 0..h {
            for i in 0..w {
                if alpha(i, j) < 0.43 {
                    continue;
                }
                let l = light(i, j);
                let edge = alpha(i - 1, j) < 0.43 || alpha(i + 1, j) < 0.43 || alpha(i, j - 1) < 0.43 || alpha(i, j + 1) < 0.43 || (art > 0.5 && i > 0 && j > 0 && (l - light(i - 1, j)).abs() + (l - light(i, j - 1)).abs() > 0.32);
                let mut ink = 0.0;
                if edge {
                    ink = 1.0;
                } else if art > 0.5 {
                    if l < 0.62 && (i + j) % 3 == 0 {
                        ink = 0.8;
                    }
                    if l < 0.42 && (i - j + 999) % 3 == 0 {
                        ink = 0.9;
                    }
                    if l < 0.25 {
                        ink = 1.0;
                    }
                } else if l < 0.45 && (i + j) % 2 == 0 {
                    ink = 0.8;
                }
                // a shaky hand drops a stroke here and there
                if art < 0.75 && hash(i, j, 61) < (1.0 - art) * 0.12 {
                    ink = if ink > 0.0 { 0.0 } else if edge { 1.0 } else { 0.0 };
                }
                if art > 0.82 && ink == 0.0 {
                    let g = grid[(j * w + i) as usize];
                    let t = 0.38;
                    let wash = |k: usize| (g[k] * t + paper[k] * (1.0 - t)) as u8;
                    self.set(x + i, y + j, [wash(0), wash(1), wash(2), 255]);
                } else if ink > 0.0 {
                    self.put(x + i, y + j, [c[0], c[1], c[2], (f32::from(c[3]) * ink) as u8]);
                }
            }
        }
        true
    }

    /// A weak point the player has found: a red ring around (`x`, `y`), a red line out to (`lx`, `ly`) and the name there, in the red of a hand's note.
    /// The name goes to the left of the line's end when it ends left of the ring.
    pub fn weak(&mut self, font: &FontArc, x: i32, y: i32, lx: i32, ly: i32, label: &str, c: [u8; 4], quality: f32) {
        let ring = 4.0_f32;
        for a in 0..24 {
            let t = a as f32 / 24.0 * std::f32::consts::TAU;
            self.put(x + (t.cos() * ring).round() as i32, y + (t.sin() * ring).round() as i32, c);
        }
        let n = (lx - x).abs().max((ly - y).abs());
        for i in 5..n {
            self.put(x + ((lx - x) as f32 * i as f32 / n as f32).round() as i32, y + ((ly - y) as f32 * i as f32 / n as f32).round() as i32, c);
        }
        let width = text_width(font, label, 12.0);
        let at = if lx < x { lx - width - 1 } else { lx + 2 };
        self.hand(font, label, at, ly - 6, 12.0, c, 0, quality);
    }

    /// Stamps a picture as ink: light and empty parts leave the paper bare, middle tones dither, dark ones are solid, the outline is always drawn.
    pub fn ink(&mut self, p: &Picture, x: i32, y: i32, w: i32, h: i32, c: [u8; 4]) {
        self.sketch(p, x, y, w, h, c, 0.5);
    }

    /// The same stamp drawn by a hand with this much `art` (0 to 1): a low one shakes (rows drift a pixel, bits of the line are missing), a middle one is as the plain stamp,
    /// a high one is clean and shades the mid tones with hatching.
    #[allow(clippy::too_many_arguments)]
    pub fn sketch(&mut self, p: &Picture, x: i32, y: i32, w: i32, h: i32, c: [u8; 4], art: f32) {
        let art = art.clamp(0.0, 1.0);
        let shake = (1.0 - art / 0.5).clamp(0.0, 1.0);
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
                let mut ink = edge || dark > 0.62 || (dark > 0.4 && (i + j) % 2 == 0) || (dark > 0.24 && i % 2 == 0 && j % 2 == 0);
                if art >= 0.65 {
                    // hatching in the mid tones: slanted strokes instead of a checker
                    ink = edge || dark > 0.62 || (dark > 0.36 && (i + j) % 3 == 0) || (dark > 0.22 && (i + j) % 5 == 0);
                }
                if ink && shake > 0.0 {
                    // the line breaks here and there, and a row wanders a pixel off
                    if hash(i, j, 41) < shake * 0.14 && !(edge && dark > 0.8) {
                        continue;
                    }
                    let drift = ((hash(j / 4, 0, 42) - 0.5) * 2.0 * shake * 1.6).round() as i32;
                    self.put(x + i + drift, y + j, c);
                    continue;
                }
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
