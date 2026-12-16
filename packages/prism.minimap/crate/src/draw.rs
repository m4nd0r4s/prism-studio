//! Draws the map, texel by texel: a hundred texels a side cost a fraction of a millisecond, and need no shader.
use crate::{MapPicture, PinLook};
use bevy::math::Vec2;

type Colour = [u8; 3];

const RIM: Colour = [0x4a, 0x3f, 0x33];
const RIM_LIGHT: Colour = [0xc2, 0xb0, 0x8a];
const BEYOND: Colour = [0x12, 0x30, 0x2f];
const INK: Colour = [0x0b, 0x1a, 0x1e];
const HERO: Colour = [0xff, 0xfb, 0xe0];
const GOLD: Colour = [0xff, 0xd9, 0x4a];
const FOE: Colour = [0xff, 0x40, 0x30];
const PERSON: Colour = [0xe8, 0xd8, 0xb8];
const PLACE: Colour = [0x70, 0xf4, 0xff];

/// The letters of the compass, a row per line, and where each one lies in the world (x, z).
const LETTERS: [([&str; 5], Vec2); 4] = [
    (["#...#", "##..#", "#.#.#", "#..##", "#...#"], Vec2::new(0.0, -1.0)),
    (["####", "#...", "###.", "#...", "####"], Vec2::new(1.0, 0.0)),
    ([".###", "#...", ".##.", "...#", "###."], Vec2::new(0.0, 1.0)),
    (["#...#", "#...#", "#.#.#", "##.##", "#...#"], Vec2::new(-1.0, 0.0)),
];
/// Texels the ring of the compass takes around the map.
const COMPASS: f32 = 9.0;
const RING: Colour = [0x2a, 0x22, 0x1e];

pub struct Scene<'a> {
    pub picture: &'a MapPicture,
    /// The middle of the map in the world (x, z).
    pub centre: Vec2,
    /// How far the camera turned around the vertical axis: what is up on the screen is up on the map.
    pub turn: f32,
    /// Where the one in the middle faces (0 is +z), in radians.
    pub heading: f32,
    /// Metres from the middle to the rim.
    pub reach: f32,
    pub dots: &'a [Vec2],
    pub pins: &'a [(Vec2, PinLook)],
    pub goal: Option<Vec2>,
    pub route: &'a [Vec2],
    /// Draw the ring with the four letters of the compass.
    pub compass: bool,
    /// Seconds, for what blinks.
    pub now: f32,
}

pub struct Canvas {
    pub side: i32,
    pub data: Vec<u8>,
}

impl Canvas {
    pub fn new(side: u32) -> Self {
        Canvas {
            side: side as i32,
            data: vec![0; (side * side * 4) as usize],
        }
    }

    fn middle(&self) -> f32 {
        self.side as f32 * 0.5
    }

    fn put(&mut self, x: i32, y: i32, c: Colour) {
        if x >= 0 && y >= 0 && x < self.side && y < self.side {
            let at = ((y * self.side + x) * 4) as usize;
            self.data[at..at + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }

    /// Texels with the centre closer than `radius` to `at`.
    fn dot(&mut self, at: Vec2, radius: f32, c: Colour) {
        let r = radius.ceil() as i32;
        let (cx, cy) = (at.x.floor() as i32, at.y.floor() as i32);
        for y in -r..=r {
            for x in -r..=r {
                if Vec2::new(x as f32, y as f32).length() <= radius {
                    self.put(cx + x, cy + y, c);
                }
            }
        }
    }

    fn diamond(&mut self, at: Vec2, radius: i32, c: Colour) {
        let (cx, cy) = (at.x.floor() as i32, at.y.floor() as i32);
        for y in -radius..=radius {
            let half = radius - y.abs();
            for x in -half..=half {
                self.put(cx + x, cy + y, c);
            }
        }
    }

    /// A triangle that points along `way`.
    fn arrow(&mut self, at: Vec2, way: Vec2, size: f32, c: Colour) {
        let side = way.perp();
        let r = size.ceil() as i32 + 1;
        for y in -r..=r {
            for x in -r..=r {
                let p = Vec2::new(x as f32, y as f32);
                let (along, across) = (p.dot(way), p.dot(side).abs());
                let width = (size - along) * 0.5;
                if along > -size * 0.7 && across <= width && along <= size {
                    self.put(at.x.floor() as i32 + x, at.y.floor() as i32 + y, c);
                }
            }
        }
    }
}

impl Scene<'_> {
    /// From the world to texels away from the middle.
    pub fn to_map(&self, p: Vec2, radius: f32) -> Vec2 {
        let (s, c) = self.turn.sin_cos();
        let d = (p - self.centre) * (radius / self.reach);
        Vec2::new(d.x * c - d.y * s, d.x * s + d.y * c)
    }

    pub fn draw(&self, canvas: &mut Canvas) {
        let (middle, side) = (canvas.middle(), canvas.side);
        let radius = middle - 3.0 - if self.compass { COMPASS } else { 0.0 };
        let centre = Vec2::splat(middle);
        let (s, c) = self.turn.sin_cos();
        let metres = self.reach / radius;
        for y in 0..side {
            for x in 0..side {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - centre;
                let far = p.length();
                if far <= radius {
                    let (u, v) = (p.x * metres, p.y * metres);
                    let colour = self
                        .picture
                        .at(self.centre + Vec2::new(u * c + v * s, v * c - u * s))
                        .unwrap_or(BEYOND);
                    canvas.put(x, y, colour);
                } else if far <= middle {
                    let colour = if far - radius < 1.0 {
                        INK
                    } else if self.compass && far < middle - 2.0 {
                        RING
                    } else if far > middle - 1.0 {
                        RIM
                    } else {
                        RIM_LIGHT
                    };
                    canvas.put(x, y, colour);
                }
            }
        }
        self.draw_route(canvas, centre, radius);
        for dot in self.dots {
            let at = self.to_map(*dot, radius);
            if at.length() < radius - 1.5 {
                canvas.dot(centre + at, 0.5, PERSON);
            }
        }
        for look in [PinLook::Person, PinLook::Place, PinLook::Foe] {
            for (at, _) in self.pins.iter().filter(|p| p.1 == look) {
                let at = self.to_map(*at, radius);
                if at.length() < radius - 1.5 {
                    match look {
                        PinLook::Person => canvas.dot(centre + at, 0.5, PERSON),
                        PinLook::Place => {
                            canvas.diamond(centre + at, 3, INK);
                            canvas.diamond(centre + at, 2, PLACE);
                        }
                        PinLook::Foe => {
                            canvas.dot(centre + at, 2.9, INK);
                            canvas.dot(centre + at, 2.0, FOE);
                        }
                    }
                }
            }
        }
        if let Some(goal) = self.goal {
            let at = self.to_map(goal, radius);
            let beat = (self.now * 5.0).sin() > 0.0;
            let edge = radius - 5.0;
            if at.length() > edge {
                let way = at.normalize();
                canvas.arrow(centre + way * edge, way, 6.5, INK);
                canvas.arrow(centre + way * edge, way, 4.5, GOLD);
            } else {
                canvas.diamond(centre + at, 5, INK);
                canvas.diamond(centre + at, if beat { 4 } else { 3 }, GOLD);
            }
        }
        if self.compass {
            self.draw_compass(canvas, centre, radius + COMPASS * 0.5);
        }
        let way = self
            .to_map(
                self.centre + Vec2::new(self.heading.sin(), self.heading.cos()),
                radius,
            )
            .normalize_or_zero();
        canvas.arrow(centre, way, 6.0, INK);
        canvas.arrow(centre, way, 4.0, HERO);
    }

    /// Four letters and the marks between them. They turn with the camera, so the letter at the top is where the screen looks.
    fn draw_compass(&self, canvas: &mut Canvas, centre: Vec2, at: f32) {
        let place = |way: Vec2| centre + self.to_map(self.centre + way, 1.0).normalize_or_zero() * at;
        for k in (0..16).filter(|k| k % 4 != 0) {
            let mark = place(Vec2::from_angle(k as f32 * std::f32::consts::TAU / 16.0));
            canvas.dot(mark, if k % 2 == 0 { 1.0 } else { 0.5 }, RIM_LIGHT);
        }
        for (k, (rows, way)) in LETTERS.iter().enumerate() {
            let middle = place(*way);
            let wide = rows[0].len() as i32;
            let (left, top) = ((middle.x - wide as f32 * 0.5).round() as i32, (middle.y - 2.5).round() as i32);
            for (j, row) in rows.iter().enumerate() {
                for (i, _) in row.bytes().enumerate().filter(|b| b.1 == b'#') {
                    canvas.put(left + i as i32, top + j as i32, if k == 0 { GOLD } else { HERO });
                }
            }
        }
    }

    /// Dots at equal distances, counted from the goal, so they stand still on the ground while one walks.
    fn draw_route(&self, canvas: &mut Canvas, centre: Vec2, radius: f32) {
        let step = self.reach / radius * 5.0;
        let mut left = step;
        for pair in self.route.windows(2).rev() {
            let (from, to) = (pair[1], pair[0]);
            let length = from.distance(to);
            while left <= length {
                let at = self.to_map(from.lerp(to, left / length.max(1e-4)), radius);
                if at.length() < radius - 1.5 && at.length() > 6.0 {
                    canvas.dot(centre + at, 1.0, INK);
                    canvas.dot(centre + at, 0.5, GOLD);
                }
                left += step;
            }
            left -= length;
        }
    }
}
