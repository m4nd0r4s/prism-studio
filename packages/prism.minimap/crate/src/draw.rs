//! Draws the map, texel by texel: a hundred texels a side cost a fraction of a millisecond, and need no shader.
use crate::places::{icon_texels, VISITED};
use crate::{MapKnown, MapPicture, PinLook};
use bevy::math::Vec2;

type Colour = [u8; 3];

const RIM: Colour = [0x4a, 0x3f, 0x33];
pub(crate) const RIM_LIGHT: Colour = [0xc2, 0xb0, 0x8a];
const BEYOND: Colour = [0x12, 0x30, 0x2f];
/// The paper of a map that does not show the ground there (not seen yet).
pub(crate) const PAPER: Colour = [0xdf, 0xd3, 0xb2];
pub(crate) const INK: Colour = [0x0b, 0x1a, 0x1e];
pub(crate) const HERO: Colour = [0xff, 0xfb, 0xe0];
pub(crate) const GOLD: Colour = [0xff, 0xd9, 0x4a];
pub(crate) const FOE: Colour = [0xff, 0x40, 0x30];
pub(crate) const PERSON: Colour = [0xe8, 0xd8, 0xb8];
pub(crate) const PLATE: Colour = [0xf4, 0xea, 0xcf];
const PLACE: Colour = [0x70, 0xf4, 0xff];

/// The letters of the compass, a row per line, and where each one lies in the world (x, z).
pub(crate) const LETTERS: [([&str; 5], Vec2); 4] = [
    (["#...#", "##..#", "#.#.#", "#..##", "#...#"], Vec2::new(0.0, -1.0)),
    (["####", "#...", "###.", "#...", "####"], Vec2::new(1.0, 0.0)),
    ([".###", "#...", ".##.", "...#", "###."], Vec2::new(0.0, 1.0)),
    (["#...#", "#...#", "#.#.#", "##.##", "#...#"], Vec2::new(-1.0, 0.0)),
];
/// Texels the ring of the compass takes around the map.
const COMPASS: f32 = 9.0;
const RING: Colour = [0x2a, 0x22, 0x1e];

/// A place the player knows, for the map to draw: where, what it is (its icon), how well it is known, and whether the pointer is on it.
pub struct ScenePlace<'a> {
    pub at: Vec2,
    pub kind: &'a str,
    pub state: u8,
    pub hovered: bool,
}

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
    /// The places the player has heard of or been to.
    pub places: &'a [ScenePlace<'a>],
    pub goal: Option<Vec2>,
    pub route: &'a [Vec2],
    /// Draw the ring with the four letters of the compass.
    pub compass: bool,
    /// Seconds, for what blinks.
    pub now: f32,
}

pub struct Canvas {
    /// Texels wide.
    pub side: i32,
    /// Texels high (the same as `side` for a round map; a sheet is wider than it is high).
    pub high: i32,
    pub data: Vec<u8>,
}

impl Canvas {
    pub fn new(side: u32) -> Self {
        Canvas::rect(side, side)
    }

    /// A canvas that is not square (the paper sheet of a big map).
    pub fn rect(wide: u32, high: u32) -> Self {
        Canvas {
            side: wide as i32,
            high: high as i32,
            data: vec![0; (wide * high * 4) as usize],
        }
    }

    fn middle(&self) -> f32 {
        self.side as f32 * 0.5
    }

    pub(crate) fn put(&mut self, x: i32, y: i32, c: Colour) {
        if x >= 0 && y >= 0 && x < self.side && y < self.high {
            let at = ((y * self.side + x) * 4) as usize;
            self.data[at..at + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }

    /// Texels with the centre closer than `radius` to `at`.
    pub(crate) fn dot(&mut self, at: Vec2, radius: f32, c: Colour) {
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

    pub(crate) fn diamond(&mut self, at: Vec2, radius: i32, c: Colour) {
        let (cx, cy) = (at.x.floor() as i32, at.y.floor() as i32);
        for y in -radius..=radius {
            let half = radius - y.abs();
            for x in -half..=half {
                self.put(cx + x, cy + y, c);
            }
        }
    }

    /// A place: its seven-texel icon (times `scale` on a map with many texels), and a gold frame round it while the pointer is on it.
    pub(crate) fn icon(&mut self, at: Vec2, kind: &str, state: u8, hovered: bool, scale: i32) {
        let (cx, cy) = (at.x.floor() as i32, at.y.floor() as i32);
        let half = 4 * scale;
        if hovered {
            for i in -(half + scale)..=(half + scale) {
                for t in 0..scale {
                    let edge = half + scale - t;
                    for (x, y) in [(i, -edge), (i, edge), (-edge, i), (edge, i)] {
                        self.put(cx + x, cy + y, GOLD);
                    }
                }
            }
        }
        // a light plate under the icon (whole for a place that was visited, every other texel for one only heard of) keeps it clear of the houses
        for y in -half..=half {
            for x in -half..=half {
                let corner = x.abs() >= half - scale + 1 && y.abs() >= half - scale + 1;
                let cell = (x.div_euclid(scale) + y.div_euclid(scale)).rem_euclid(2) == 0;
                if !corner && (state >= VISITED || cell) {
                    self.put(cx + x, cy + y, PLATE);
                }
            }
        }
        for (x, y, c) in icon_texels(kind, if state >= VISITED { VISITED } else { state }) {
            for j in 0..scale {
                for i in 0..scale {
                    self.put(cx + x * scale + i - scale / 2, cy + y * scale + j - scale / 2, c);
                }
            }
        }
    }

    /// A triangle that points along `way`.
    pub(crate) fn arrow(&mut self, at: Vec2, way: Vec2, size: f32, c: Colour) {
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

/// Texels from the middle of a map to the edge of its ground, for a map `side` texels wide.
pub fn ground_radius(side: f32, compass: bool) -> f32 {
    side * 0.5 - 3.0 - if compass { COMPASS } else { 0.0 }
}

/// From texels away from the middle of a map back to the world (x, z): what `Scene::to_map` undoes.
pub fn to_world(offset: Vec2, radius: f32, reach: f32, turn: f32, centre: Vec2) -> Vec2 {
    let (s, c) = turn.sin_cos();
    let d = Vec2::new(offset.x * c + offset.y * s, offset.y * c - offset.x * s) * (reach / radius);
    centre + d
}

impl Scene<'_> {
    /// From the world to texels away from the middle.
    pub fn to_map(&self, p: Vec2, radius: f32) -> Vec2 {
        let (s, c) = self.turn.sin_cos();
        let d = (p - self.centre) * (radius / self.reach);
        Vec2::new(d.x * c - d.y * s, d.x * s + d.y * c)
    }

    /// The colour of the ground at a point of the world. A map with fog shows the ground only where the player sees or has seen, or a sheet draws it (a sheet's disc is shifted by its error); the rest is paper.
    fn ground(&self, p: Vec2, known: Option<&MapKnown>) -> Colour {
        match known {
            None => self.picture.at(p).unwrap_or(BEYOND),
            Some(k) => match k.sees(p, self.centre) {
                Some(shift) => self.picture.at(p - shift).unwrap_or(BEYOND),
                None => PAPER,
            },
        }
    }

    pub fn draw(&self, canvas: &mut Canvas) {
        self.draw_with(canvas, None);
    }

    /// The same, with the ground hidden where the player has not seen it (see [`MapKnown`]).
    pub fn draw_known(&self, canvas: &mut Canvas, known: &MapKnown) {
        self.draw_with(canvas, Some(known));
    }

    fn draw_with(&self, canvas: &mut Canvas, known: Option<&MapKnown>) {
        let (middle, side) = (canvas.middle(), canvas.side);
        let radius = ground_radius(canvas.side as f32, self.compass);
        let centre = Vec2::splat(middle);
        let (s, c) = self.turn.sin_cos();
        let metres = self.reach / radius;
        for y in 0..side {
            for x in 0..side {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - centre;
                let far = p.length();
                if far <= radius {
                    // a texel that covers many metres is the average of nine samples, or the map shows stripes of houses and flickers as it turns
                    let spread = if metres > 1.5 { 0.33 } else { 0.0 };
                    let taps: &[(f32, f32)] = if spread > 0.0 { &[(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 0.0), (0.0, 0.0), (1.0, 0.0), (-1.0, 1.0), (0.0, 1.0), (1.0, 1.0)] } else { &[(0.0, 0.0)] };
                    let (mut sum, mut n) = ([0u32; 3], 0u32);
                    for (dx, dy) in taps {
                        let (u, v) = ((p.x + dx * spread) * metres, (p.y + dy * spread) * metres);
                        let colour = self.ground(self.centre + Vec2::new(u * c + v * s, v * c - u * s), known);
                        for k in 0..3 {
                            sum[k] += colour[k] as u32;
                        }
                        n += 1;
                    }
                    canvas.put(x, y, [(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8]);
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
        for place in self.places {
            let at = self.to_map(place.at, radius);
            if at.length() < radius - 4.5 {
                canvas.icon(centre + at, place.kind, place.state, place.hovered, (canvas.side as f32 / 130.0).round().max(1.0) as i32);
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
