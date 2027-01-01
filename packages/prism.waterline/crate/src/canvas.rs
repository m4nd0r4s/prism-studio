//! The pixel canvas: a picture of the size of the art that a script draws anew each frame. The alpha says what a pixel is:
//! 255 a body (lit, with a rim, and seen in the mirror), 1 to 200 a line, 201 to 254 a shadow in the water.
use bevy::prelude::*;

pub const W: i32 = 480;
pub const H: i32 = 270;
const LINE: f32 = 200.0;

/// A picture to draw from: rgba bytes.
#[derive(Clone, Copy)]
pub struct Art<'a> {
    pub data: &'a [u8],
    pub w: i32,
    pub h: i32,
}
impl Art<'_> {
    fn get(&self, x: i32, y: i32) -> Option<[u8; 4]> {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return None;
        }
        let i = ((y * self.w + x) * 4) as usize;
        let p = self.data.get(i..i + 4)?;
        (p[3] > 127).then(|| [p[0], p[1], p[2], 255])
    }
}

pub struct Canvas {
    pub data: Vec<u8>,
    /// The column of the place at the left edge: what scripts draw is in pixels of the place.
    pub view: i32,
}
impl Default for Canvas {
    fn default() -> Self {
        Self { data: vec![0; (W * H * 4) as usize], view: 0 }
    }
}

impl Canvas {
    pub fn clear(&mut self) {
        self.data.fill(0);
    }
    pub fn put(&mut self, x: i32, y: i32, c: [u8; 4]) {
        let x = x - self.view;
        if (0..W).contains(&x) && (0..H).contains(&y) {
            let i = ((y * W + x) * 4) as usize;
            self.data[i..i + 4].copy_from_slice(&c);
        }
    }
    pub fn at(&self, x: i32, y: i32) -> [u8; 4] {
        let i = ((y * W + x - self.view) * 4) as usize;
        self.data[i..i + 4].try_into().expect("four bytes")
    }

    /// Frame `frame` of `frames` side by side; `x`, `y` is the top left corner.
    pub fn sprite(&mut self, art: Art, frame: i32, frames: i32, x: i32, y: i32, flip: bool) {
        let w = art.w / frames.max(1);
        let from = frame.rem_euclid(frames.max(1)) * w;
        for v in 0..art.h {
            for u in 0..w {
                if let Some(c) = art.get(from + if flip { w - 1 - u } else { u }, v) {
                    self.put(x + u, y + v, c);
                }
            }
        }
    }

    /// A body that swims: the picture looks to the left, its columns go up and down in a wave that grows toward the tail.
    /// `x`, `y` is its middle, `shadow` above 0 draws it as a dark shape of that strength.
    #[allow(clippy::too_many_arguments)]
    pub fn swim(&mut self, art: Art, x: f32, y: f32, right: bool, scale: f32, phase: f32, bend: f32, tilt: f32, shadow: f32) {
        let (w, h) = ((art.w as f32 * scale).round().max(1.0) as i32, (art.h as f32 * scale).round().max(1.0) as i32);
        for u in 0..w {
            let k = (u as f32 + 0.5) / w as f32;
            let lift = (phase - k * 4.0).sin() * k * k * bend + (k - 0.5) * tilt * w as f32;
            let px = if right { x + w as f32 / 2.0 - u as f32 } else { x - w as f32 / 2.0 + u as f32 };
            for v in 0..h {
                let from = ((u as f32 + 0.5) / scale) as i32;
                if let Some(mut c) = art.get(from, ((v as f32 + 0.5) / scale) as i32) {
                    if shadow > 0.0 {
                        c[3] = 200 + (shadow.clamp(0.0, 1.0) * 54.0) as u8;
                    }
                    self.put(px.floor() as i32, (y - h as f32 / 2.0 + v as f32 + lift).floor() as i32, c);
                }
            }
        }
    }

    /// A line that hangs by `sag` pixels in its middle. `dash` 0 is whole, 3 leaves every third pixel out. `solid` makes it a body (a rod).
    #[allow(clippy::too_many_arguments)]
    pub fn line(&mut self, a: Vec2, b: Vec2, sag: f32, c: [f32; 3], alpha: f32, dash: i32, solid: bool) {
        let n = (b - a).abs().max_element().ceil().max(1.0) as i32 + sag.abs() as i32;
        let bytes = [byte(c[0]), byte(c[1]), byte(c[2]), if solid { 255 } else { (alpha.clamp(0.0, 1.0) * LINE) as u8 }];
        let mut last = IVec2::MIN;
        let mut step = 0;
        for i in 0..=n {
            let k = i as f32 / n as f32;
            let p = a.lerp(b, k) + Vec2::new(0.0, (k * (1.0 - k)) * 4.0 * sag);
            let p = p.floor().as_ivec2();
            if p == last {
                continue;
            }
            last = p;
            step += 1;
            if dash > 0 && step % dash == 0 {
                continue;
            }
            // a thin line does not cover a body
            if !solid && (0..W).contains(&(p.x - self.view)) && (0..H).contains(&p.y) && self.at(p.x, p.y)[3] == 255 {
                continue;
            }
            self.put(p.x, p.y, bytes);
        }
    }

    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: [f32; 3], alpha: f32) {
        let bytes = [byte(c[0]), byte(c[1]), byte(c[2]), if alpha >= 1.0 { 255 } else { (alpha.clamp(0.0, 1.0) * LINE) as u8 }];
        for v in y..y + h {
            for u in x..x + w {
                self.put(u, v, bytes);
            }
        }
    }
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two frames of 2 by 1: red then nothing, green then blue.
    const TWO: [u8; 16] = [255, 0, 0, 255, 0, 0, 0, 0, 0, 255, 0, 255, 0, 0, 255, 255];
    fn two() -> Art<'static> {
        Art { data: &TWO, w: 4, h: 1 }
    }

    #[test]
    fn frames_and_mirrors() {
        let mut c = Canvas::default();
        c.sprite(two(), 0, 2, 10, 5, false);
        assert_eq!((c.at(10, 5), c.at(11, 5)[3]), ([255, 0, 0, 255], 0));
        c.sprite(two(), 1, 2, 20, 5, true);
        assert_eq!((c.at(20, 5), c.at(21, 5)), ([0, 0, 255, 255], [0, 255, 0, 255]));
        c.sprite(two(), 1, 2, -1, 5, false);
        assert_eq!(c.at(0, 5), [0, 0, 255, 255], "what is outside is cut");
    }

    #[test]
    fn a_view_further_on_shows_what_is_there() {
        let mut c = Canvas { view: 600, ..default() };
        c.rect(610, 5, 1, 1, [1.0, 0.0, 0.0], 1.0);
        c.rect(10, 5, 1, 1, [1.0, 0.0, 0.0], 1.0);
        c.line(Vec2::new(606.0, 5.0), Vec2::new(614.0, 5.0), 0.0, [1.0; 3], 0.5, 0, false);
        assert_eq!((c.at(610, 5)[3], c.at(608, 5)[3]), (255, 100));
        assert_eq!(c.data.chunks(4).filter(|p| p[3] == 255).count(), 1, "what is out of the view is cut");
    }

    #[test]
    fn a_line_is_no_body_and_goes_behind_one() {
        let mut c = Canvas::default();
        c.rect(12, 5, 1, 1, [1.0, 0.0, 0.0], 1.0);
        c.line(Vec2::new(10.0, 5.0), Vec2::new(15.0, 5.0), 0.0, [1.0; 3], 0.5, 0, false);
        assert_eq!(c.at(12, 5)[3], 255);
        assert_eq!(c.at(11, 5)[3], 100);
        c.clear();
        c.line(Vec2::new(10.0, 5.0), Vec2::new(30.0, 5.0), 6.0, [1.0; 3], 0.5, 0, false);
        assert!(c.at(20, 11)[3] > 0 || c.at(20, 10)[3] > 0, "it hangs");
    }

    #[test]
    fn a_swimmer_looks_where_it_goes_and_a_shadow_is_no_body() {
        let mut c = Canvas::default();
        c.swim(two(), 50.0, 50.0, false, 1.0, 0.0, 0.0, 0.0, 0.0);
        let left: Vec<i32> = (40..60).filter(|x| c.at(*x, 49)[0] == 255 || c.at(*x, 50)[0] == 255).collect();
        c.clear();
        c.swim(two(), 50.0, 50.0, true, 1.0, 0.0, 0.0, 0.0, 0.0);
        let right: Vec<i32> = (40..60).filter(|x| c.at(*x, 49)[0] == 255 || c.at(*x, 50)[0] == 255).collect();
        assert!(left[0] < right[0], "{left:?} {right:?}");
        c.clear();
        c.swim(two(), 50.0, 50.0, true, 2.0, 0.0, 0.0, 0.0, 1.0);
        let most = c.data.chunks(4).map(|p| p[3]).max().unwrap();
        assert_eq!(most, 254);
    }
}
