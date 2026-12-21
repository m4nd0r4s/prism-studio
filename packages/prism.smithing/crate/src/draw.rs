//! Drawing the bar onto a `prism_sheets::Sheet`: a view from above (the width, the bend, the eye) and a side profile (the thickness, the edge), coloured by heat.
use crate::bar::{Bar, M, N};
use prism_sheets::Sheet;

/// Where and how big the bar is drawn.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// Left end of the bar on the sheet, and the line of the axis (top view) and of the base of the side profile.
    pub x: f32,
    pub top_y: f32,
    pub side_y: f32,
    /// Pixels in a centimetre along and across, and in a centimetre of thickness (the side profile is stretched so a few millimetres show).
    pub scale: f32,
    pub thick_scale: f32,
}

/// The outline a piece should reach: half widths along its length (`profile`: fractions 0 to 1 along, half width in cm), and the thickness it should have.
#[derive(Clone, Debug, Default)]
pub struct Ghost {
    pub length: f64,
    pub profile: Vec<(f64, f64)>,
    pub thick: f64,
}

impl Ghost {
    pub fn half_width(&self, along: f64) -> f64 {
        let mut last = (0.0, self.profile.first().map_or(0.0, |p| p.1));
        for &(f, w) in &self.profile {
            if along <= f {
                let span = (f - last.0).max(1e-9);
                return last.1 + (w - last.1) * (along - last.0) / span;
            }
            last = (f, w);
        }
        last.1
    }
}

/// The colour the oxide of tempering leaves on polished steel, by the heat it was tempered at (degrees): pale straw, straw, bronze, purple, blue, pale blue, and plain grey when the temper is gone.
pub fn oxide_colour(t: f64) -> [u8; 3] {
    const RAMP: [(f64, [f64; 3]); 8] = [
        (150.0, [150.0, 152.0, 156.0]),
        (190.0, [214.0, 208.0, 168.0]),
        (225.0, [228.0, 188.0, 88.0]),
        (260.0, [188.0, 118.0, 40.0]),
        (285.0, [140.0, 60.0, 128.0]),
        (315.0, [52.0, 76.0, 196.0]),
        (345.0, [112.0, 152.0, 206.0]),
        (380.0, [128.0, 130.0, 138.0]),
    ];
    let t = t.clamp(RAMP[0].0, RAMP[7].0);
    for pair in RAMP.windows(2) {
        let ((t0, a), (t1, b)) = (pair[0], pair[1]);
        if t <= t1 {
            let k = (t - t0) / (t1 - t0);
            let mix = |i: usize| (a[i] + (b[i] - a[i]) * k).round() as u8;
            return [mix(0), mix(1), mix(2)];
        }
    }
    [128, 130, 138]
}

/// The colour of steel at a temperature in degrees: grey, then dull red, cherry, orange, yellow, white.
pub fn heat_colour(t: f64) -> [u8; 4] {
    const RAMP: [(f64, [f64; 3]); 14] = [
        (20.0, [112.0, 116.0, 124.0]),
        (180.0, [150.0, 150.0, 150.0]),
        (240.0, [210.0, 184.0, 92.0]),
        (290.0, [150.0, 90.0, 150.0]),
        (340.0, [70.0, 100.0, 184.0]),
        (450.0, [104.0, 100.0, 112.0]),
        // the glow: the colours come on at lower heats than they did and each is brighter, so that the hot part of a bar is plainly lit: a dull red that already warms the iron, a hard cherry red,
        // an orange, a warm yellow, and white (the picture is made in a few colours: these are meant to fall on its reds, its orange-rust, its gold and its pale yellow)
        (560.0, [112.0, 36.0, 34.0]),
        (650.0, [172.0, 42.0, 52.0]),
        (760.0, [250.0, 62.0, 44.0]),
        (880.0, [236.0, 104.0, 40.0]),
        (940.0, [238.0, 122.0, 44.0]),
        (1010.0, [242.0, 152.0, 50.0]),
        (1130.0, [255.0, 214.0, 96.0]),
        (1300.0, [255.0, 248.0, 206.0]),
    ];
    let t = t.clamp(RAMP[0].0, RAMP[13].0);
    for pair in RAMP.windows(2) {
        let ((t0, a), (t1, b)) = (pair[0], pair[1]);
        if t <= t1 {
            let k = (t - t0) / (t1 - t0);
            let mix = |i: usize| (a[i] + (b[i] - a[i]) * k).round() as u8;
            return [mix(0), mix(1), mix(2), 255];
        }
    }
    [255, 248, 214, 255]
}

fn shade(c: [u8; 4], k: f32) -> [u8; 4] {
    let f = |v: u8| (f32::from(v) * k).clamp(0.0, 255.0) as u8;
    [f(c[0]), f(c[1]), f(c[2]), c[3]]
}

fn quad(sheet: &mut Sheet, cx: f32, cy: f32, dir: (f32, f32), half_along: f32, half_across: f32, c: [u8; 4]) {
    let n = (-dir.1, dir.0);
    let r = half_along.hypot(half_across) + 1.0;
    for py in (cy - r).floor() as i32..=(cy + r).ceil() as i32 {
        for px in (cx - r).floor() as i32..=(cx + r).ceil() as i32 {
            let (dx, dy) = (px as f32 + 0.5 - cx, py as f32 + 0.5 - cy);
            if (dx * dir.0 + dy * dir.1).abs() <= half_along && (dx * n.0 + dy * n.1).abs() <= half_across {
                sheet.set(px, py, c);
            }
        }
    }
}

/// The bar seen from above: each strip of each slice as a little parallelogram. A cracked slice shows a dark seam; the eye shows as a hole.
pub fn top(sheet: &mut Sheet, bar: &Bar, view: &View) {
    let axis = bar.axis();
    for i in 0..N {
        let (ax, ay, a) = axis[i];
        let dir = (a.cos() as f32, a.sin() as f32);
        let n = (-dir.1, dir.0);
        let base = heat_colour(bar.t[i]);
        let mut v = bar.y0[i];
        for j in 0..M {
            let k = i * M + j;
            let across = bar.dy[k];
            let centre = v + across / 2.0;
            v += across;
            let (px, py) = (view.x + ax as f32 * view.scale + n.0 * centre as f32 * view.scale, view.top_y + ay as f32 * view.scale + n.1 * centre as f32 * view.scale);
            let thick = bar.h(i, j);
            let light = 0.78 + 0.22 * (thick / 1.4).min(1.0) as f32;
            let mut c = shade(base, light);
            if bar.hard[i] > 0.5 && bar.t[i] < 450.0 {
                c = [c[0].saturating_sub(10), c[1].saturating_add(4), c[2].saturating_add(18), 255];
            }
            let slot = if j == 0 || j == M - 1 { 0.85 } else { 1.0 };
            quad(sheet, px, py, dir, (bar.ds[i] as f32 * view.scale / 2.0 + 0.6).max(0.8), (across as f32 * view.scale / 2.0 + 0.3).max(0.5), shade(c, slot));
        }
        if bar.crack[i] > 0.0 {
            let (cx, cy) = (view.x + ax as f32 * view.scale, view.top_y + ay as f32 * view.scale);
            let half = bar.width_at(i) as f32 * view.scale / 2.0;
            sheet.line((cx - n.0 * half) as i32, (cy - n.1 * half) as i32, (cx + n.0 * half) as i32, (cy + n.1 * half) as i32, [24, 12, 12, 255]);
        }
    }
    if let Some(eye) = &bar.eye {
        let (i, side) = (eye.at.floor() as usize, 1.0);
        let (ax, ay, a) = axis[i.min(N - 1)];
        let gap = bar.eye_gap(i.min(N - 1), side).max(bar.eye_gap(i.min(N - 1), -side));
        if gap > 0.1 {
            let mid = bar.y0[i.min(N - 1)] + bar.width_at(i.min(N - 1)) / 2.0;
            let (cx, cy) = (view.x + ax as f32 * view.scale - (a.sin() * mid) as f32 * view.scale, view.top_y + ay as f32 * view.scale + (a.cos() * mid) as f32 * view.scale);
            quad(sheet, cx, cy, (a.cos() as f32, a.sin() as f32), eye.half_length as f32 * view.scale, gap as f32 * view.scale / 2.0, [20, 16, 22, 255]);
        }
    }
}

/// The bar from the side: the thickness of each slice standing on a base line, with the edge strips showing as a lighter top.
pub fn side(sheet: &mut Sheet, bar: &Bar, view: &View) {
    for i in 0..N {
        let x0 = view.x + bar.at(i as f64) as f32 * view.scale;
        let w = (bar.ds[i] as f32 * view.scale).max(1.0);
        let h = (bar.thick_at(i) as f32 * view.thick_scale).max(1.0);
        let c = heat_colour(bar.t[i]);
        sheet.rect(x0.round() as i32, (view.side_y - h).round() as i32, w.ceil() as i32 + 1, h.round().max(1.0) as i32, shade(c, 0.9));
        sheet.rect(x0.round() as i32, (view.side_y - h).round() as i32, w.ceil() as i32 + 1, 1, shade(c, 1.15));
        if bar.crack[i] > 0.0 {
            sheet.line(x0.round() as i32, view.side_y as i32, x0.round() as i32, (view.side_y - h) as i32, [24, 12, 12, 255]);
        }
    }
}

/// The target outline, dotted, around a straight axis (top) and its thickness (side).
pub fn ghost(sheet: &mut Sheet, target: &Ghost, view: &View, c: [u8; 4]) {
    let steps = (target.length as f32 * view.scale / 3.0).max(2.0) as i32;
    for s in 0..=steps {
        if s % 2 == 1 {
            continue;
        }
        let along = f64::from(s) / f64::from(steps);
        let x = (view.x + (along * target.length) as f32 * view.scale).round() as i32;
        let half = (target.half_width(along) as f32 * view.scale).round() as i32;
        sheet.put(x, view.top_y as i32 - half, c);
        sheet.put(x, view.top_y as i32 + half, c);
        sheet.put(x, (view.side_y - target.thick as f32 * view.thick_scale).round() as i32, c);
    }
    let end = (view.x + target.length as f32 * view.scale).round() as i32;
    sheet.line(end, view.top_y as i32 - 6, end, view.top_y as i32 + 6, c);
}
