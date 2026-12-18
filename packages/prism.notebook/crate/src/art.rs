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

/// The picture of a section, as 25 characters of 0 and 1 (5 by 5), by a name or given whole.
pub fn icon_bits(name: &str) -> &str {
    match name {
        "jobs" => "0111001001010010101011110",
        "bestiary" => "0010001110111110111001010",
        "people" => "0111001110011100101011111",
        "standing" => "1000110101011100111001110",
        "me" => "0010001110001000111001010",
        "skills" => "0010001110010100010011111",
        other => other,
    }
}

/// A cloth tab: its colour, a light line along the top and a dark one under it, the corners on its free side cut, and its icon, bigger when it is the open one.
pub fn draw_tab(s: &mut Sheet, colour: &str, icon: &str, active: bool) {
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
    let bits = icon_bits(icon);
    if bits.len() == 25 {
        let ink = if active { parse_colour("#fff0c8") } else { parse_colour("#e8d8b0") };
        let (ox, oy) = (if active { 10 } else { 6 }, (h - 15) / 2);
        for (k, c) in bits.chars().enumerate() {
            if c == '1' {
                let (cx, cy) = (k as i32 % 5, k as i32 / 5);
                s.rect(ox + cx * 3, oy + cy * 3, 3, 3, ink);
            }
        }
    }
}
