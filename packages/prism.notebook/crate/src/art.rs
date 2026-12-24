//! The pictures of the parts of the book, drawn in whole texels with the Bayer dither of the mockup: paper, leather, tabs.
use ab_glyph::FontArc;
use prism_sheets::{Sheet, hash, parse_colour};

fn bayer(x: i32, y: i32) -> f32 {
    const M: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    f32::from(M[((y & 3) * 4 + (x & 3)) as usize]) / 16.0
}

/// A page of paper: a warm dither, darker towards the spine and the corners, a soft shadow in the gutter, faint blue rules and the page number at the foot.
/// `right` says which side of the spine it is on (the spine is its left edge).
pub fn draw_page(s: &mut Sheet, right: bool, number: i32, font: Option<&FontArc>) {
    let (w, h) = (s.w as i32, s.h as i32);
    let (light, dark) = (parse_colour("#e6d3a0"), parse_colour("#cfb984"));
    for y in 0..h {
        for x in 0..w {
            // blocks of 2 by 2 texels, like the pixels of the mockup
            let (bx, by) = (x / 2, y / 2);
            let noise = ((bx * 7 + by * 11).rem_euclid(19)) as f32 / 50.0;
            let from_spine = if right { bx } else { w / 2 - 1 - bx };
            let f = if noise + (from_spine as f32) < 6.0 { 0.9 } else { noise + (((bx - w / 4) as f32).hypot((by - h / 4) as f32)) / 170.0 };
            s.set(x, y, if f > bayer(bx, by) { dark } else { light });
        }
    }
    // the gutter: a shadow that fades away from the spine
    for i in 0..12 {
        let x = if right { i } else { w - 1 - i };
        let a = (0.045 * (12 - i) as f32 * 255.0 * 0.5) as u8;
        for y in 0..h {
            s.put(x, y, [0x4a, 0x30, 0x18, a]);
        }
    }
    // faint ruled lines
    let mut y = 44;
    while y < h - 16 {
        for x in 12..w - 12 {
            s.put(x, y + 14, [0x2a, 0x3a, 0x5a, 30]);
        }
        y += 18;
    }
    if let (Some(font), true) = (font, number > 0) {
        s.text(font, &number.to_string(), if right { w - 26 } else { 12 }, h - 22, 13.0, parse_colour("#8a7050"), 0);
    }
}

/// The leather of the cover, seen from outside: a dither of two browns, a groove along the spine, a worn edge, stitches, and reinforced corners.
pub fn draw_leather(s: &mut Sheet) {
    let (w, h) = (s.w as i32, s.h as i32);
    let (a, b) = (parse_colour("#5a2e1a"), parse_colour("#46220f"));
    for y in 0..h {
        for x in 0..w {
            let (bx, by) = (x / 2, y / 2);
            let f = ((bx * 5 + by * 3).rem_euclid(11)) as f32 / 25.0 + 0.2 + (hash(bx, by, 5) - 0.5) * 0.18;
            s.set(x, y, if f > bayer(bx, by) { b } else { a });
        }
    }
    let (edge, groove, stitch, patch) = (parse_colour("#7a4428"), parse_colour("#2a1408"), parse_colour("#9a6a40"), parse_colour("#3a1c0e"));
    for x in 0..w {
        s.set(x, 0, edge);
        s.set(x, 1, edge);
        s.set(x, h - 1, groove);
        s.set(x, h - 2, groove);
    }
    for y in 0..h {
        s.set(0, y, edge);
        s.set(w - 1, y, groove);
    }
    // the spine
    for x in w / 2 - 4..w / 2 + 4 {
        for y in 0..h {
            s.set(x, y, groove);
        }
    }
    // stitches along the border
    let m = 7;
    let mut t = m;
    while t < w - m {
        for k in 0..4 {
            if (t + k) < w - m && !(w / 2 - 8..w / 2 + 8).contains(&(t + k)) {
                s.set(t + k, m, stitch);
                s.set(t + k, h - 1 - m, stitch);
            }
        }
        t += 8;
    }
    let mut t = m;
    while t < h - m {
        for k in 0..4 {
            if t + k < h - m {
                s.set(m, t + k, stitch);
                s.set(w - 1 - m, t + k, stitch);
            }
        }
        t += 8;
    }
    // corner patches
    for (cx, cy, sx, sy) in [(0, 0, 1, 1), (w - 1, 0, -1, 1), (0, h - 1, 1, -1), (w - 1, h - 1, -1, -1)] {
        for dy in 0..22 {
            for dx in 0..(22 - dy) {
                s.set(cx + sx * dx, cy + sy * dy, if dx + dy > 19 { edge } else { patch });
            }
        }
    }
}

/// The picture of a section, by a name or given whole: 49 characters of 0 and 1 (7 by 7, drawn twice as big) or the older 25 (5 by 5, three times as big).
pub fn icon_bits(name: &str) -> &str {
    match name {
        // a ledger: the page with its lines
        "jobs" => "1111111100000110111011000001101110110000011111111",
        // a book with its spine and lines
        "archive" | "bestiary" => "0111110101000110101011010001101010110100010111110",
        // a bust
        "people" => "0011100011111001111100011100011111011111111111111",
        // a medal star
        "standing" => "0001000001110011111110111110001110001101100100010",
        // a figure
        "me" => "0011100001110000010000111110101110100101000010100",
        // a sword
        "skills" => "0000001000001100001101001100011100000110000100100",
        // a drop of wax
        "seals" => "0001000001110001111100111110111111111111110111110",
        other => other,
    }
}

/// A cloth tab: its colour, a light line along the top and a dark one under it, the corners on its free side cut, its icon and its name, brighter and wider when it is the open one.
pub fn draw_tab(s: &mut Sheet, colour: &str, icon: &str, name: &str, active: bool, font: Option<&FontArc>) {
    let (w, h) = (s.w as i32, s.h as i32);
    let base = parse_colour(colour);
    s.rect(0, 0, w, h, base);
    for x in 0..w {
        s.put(x, 0, [255, 255, 255, 60]);
        s.put(x, 1, [255, 255, 255, 30]);
        s.put(x, h - 1, [0, 0, 0, 70]);
        s.put(x, h - 2, [0, 0, 0, 40]);
    }
    // a cloth weave
    for y in 2..h - 2 {
        for x in 0..w {
            if (x + y) % 4 == 0 {
                s.put(x, y, [0, 0, 0, 22]);
            }
        }
    }
    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (2, 0), (0, 2)] {
        s.set(w - 1 - dx, dy, [0; 4]);
        s.set(w - 1 - dx, h - 1 - dy, [0; 4]);
    }
    let ink = if active { parse_colour("#fff6dc") } else { parse_colour("#eadcb8") };
    let shade = [0x14, 0x0c, 0x08, 150];
    let bits = icon_bits(icon);
    let (cells, scale) = match bits.len() {
        49 => (7, 2),
        25 => (5, 3),
        _ => (0, 0),
    };
    let ox = if active { 7 } else { 5 };
    if cells > 0 {
        let oy = (h - cells * scale) / 2;
        // a dark edge under the drawing keeps it apart from any colour of leather
        for pass in [1, 0] {
            for (k, c) in bits.chars().enumerate() {
                if c == '1' {
                    let (cx, cy) = (k as i32 % cells, k as i32 / cells);
                    let (x, y) = (ox + cx * scale, oy + cy * scale);
                    if pass == 1 {
                        s.rect(x + 1, y + 1, scale, scale, shade);
                    } else {
                        s.rect(x, y, scale, scale, ink);
                    }
                }
            }
        }
    }
    if let (Some(font), false) = (font, name.is_empty()) {
        let at = ox + cells * scale + 5;
        s.text(font, name, at + 1, (h - 14) / 2 + 1, 12.5, shade, 0);
        s.text(font, name, at, (h - 14) / 2, 12.5, ink, 0);
    }
}
