//! The big map as a sheet of paper: a rectangle with the north up, ground where the player has seen it and paper where not (a ragged edge and a faint graticule),
//! the places as pins (a square of the colour of what the place is to the player, its icon in it, a stalk to the spot), the circle of a rumour, the way, a compass rose.
//! It is drawn by the same texels as the round map, so it needs no shader.
use crate::draw::{Canvas, FOE, GOLD, HERO, INK, LETTERS, PAPER, PLATE};
use crate::places::HEARD;
use crate::{MapKnown, MapPicture};
use bevy::math::Vec2;

type Colour = [u8; 3];

/// What a pin of a place says by its colour.
const ASKED: Colour = [0x2f, 0x6f, 0xd0];
const TRADE: Colour = [0xe0, 0xa0, 0x20];
const RUMOUR: Colour = [0x8c, 0x4a, 0x3a];
const HEARD_OF: Colour = [0x8a, 0x7a, 0x5a];
/// The paper beyond the world, and the faint lines of the graticule on the paper.
const EDGE: Colour = [0xcb, 0xbd, 0x98];
const GRID: Colour = [0xd2, 0xc5, 0xa0];
/// Metres between the lines of the graticule.
const GRID_METRES: f32 = 50.0;
/// Texels from the middle of a pin's plate down to the spot it marks, and half the plate (with its frame).
pub const PIN_LIFT: f32 = 9.0;
pub const PIN_HALF: i32 = 6;

/// A place for the sheet to draw.
pub struct SheetPlace<'a> {
    pub at: Vec2,
    pub kind: &'a str,
    pub state: u8,
    /// The pointer is on it.
    pub hovered: bool,
    /// The player picked it from the list.
    pub selected: bool,
    /// What the quest asks the player to go to.
    pub asked: bool,
    /// Metres of the circle of a rumour (0: none).
    pub circle: f32,
}

pub struct Sheet<'a> {
    pub picture: &'a MapPicture,
    /// Where the player stands: the ground they see is round here.
    pub eye: Vec2,
    /// The middle of the sheet in the world (x, z).
    pub look: Vec2,
    /// Metres from the middle to the top and the bottom of the sheet.
    pub reach: f32,
    /// Where the player faces (0 is +z), in radians.
    pub heading: f32,
    pub places: &'a [SheetPlace<'a>],
    pub goal: Option<Vec2>,
    pub route: &'a [Vec2],
    /// Seconds, for what blinks.
    pub now: f32,
}

/// Metres a texel covers on a canvas `high` texels tall.
pub fn metres_per_texel(reach: f32, high: f32) -> f32 {
    reach * 2.0 / high.max(1.0)
}

/// From a texel of the sheet (from its top left) back to the world.
pub fn sheet_world(texel: Vec2, size: Vec2, look: Vec2, reach: f32) -> Vec2 {
    look + (texel - size * 0.5) * metres_per_texel(reach, size.y)
}

/// From the world to a texel of the sheet (from its top left).
pub fn sheet_texel(p: Vec2, size: Vec2, look: Vec2, reach: f32) -> Vec2 {
    size * 0.5 + (p - look) / metres_per_texel(reach, size.y)
}

impl Sheet<'_> {
    fn ground(&self, p: Vec2, known: Option<&MapKnown>) -> (Colour, bool) {
        let shift = match known {
            None => Some(Vec2::ZERO),
            Some(k) => k.sees(p, self.eye),
        };
        match shift {
            Some(s) => (self.picture.at(p - s).unwrap_or(EDGE), true),
            None => (PAPER, false),
        }
    }

    fn texel(&self, p: Vec2, size: Vec2) -> Vec2 {
        sheet_texel(p, size, self.look, self.reach)
    }

    pub fn draw(&self, canvas: &mut Canvas, known: Option<&MapKnown>) {
        let (w, h) = (canvas.side, canvas.high);
        let size = Vec2::new(w as f32, h as f32);
        let metres = metres_per_texel(self.reach, size.y);
        let spread = if metres > 1.5 { 0.33 } else { 0.0 };
        let taps: &[(f32, f32)] = if spread > 0.0 { &[(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 0.0), (0.0, 0.0), (1.0, 0.0), (-1.0, 1.0), (0.0, 1.0), (1.0, 1.0)] } else { &[(0.0, 0.0)] };
        let mut seen = vec![false; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let p = sheet_world(Vec2::new(x as f32 + 0.5, y as f32 + 0.5), size, self.look, self.reach);
                let (mut sum, mut n, mut centre_seen) = ([0u32; 3], 0u32, false);
                for (dx, dy) in taps {
                    let (c, s) = self.ground(p + Vec2::new(*dx, *dy) * (spread * metres), known);
                    if *dx == 0.0 && *dy == 0.0 {
                        centre_seen = s;
                    }
                    for k in 0..3 {
                        sum[k] += c[k] as u32;
                    }
                    n += 1;
                }
                let mut colour = [(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8];
                if !centre_seen && (p.x.rem_euclid(GRID_METRES) < metres || p.y.rem_euclid(GRID_METRES) < metres) {
                    colour = GRID;
                }
                seen[(y * w + x) as usize] = centre_seen;
                canvas.put(x, y, colour);
            }
        }
        // the edge of what was seen is ragged, as a map that was drawn from walking: every other texel next to the paper turns to paper
        for y in 0..h {
            for x in 0..w {
                if !seen[(y * w + x) as usize] || (x + y) % 2 != 0 {
                    continue;
                }
                let ragged = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dy)| {
                    let (nx, ny) = (x + dx, y + dy);
                    nx >= 0 && ny >= 0 && nx < w && ny < h && !seen[(ny * w + nx) as usize]
                });
                if ragged {
                    canvas.put(x, y, PAPER);
                }
            }
        }
        self.draw_route(canvas, size, metres);
        // the circles of the rumours first, so that a pin is over them
        for place in self.places.iter().filter(|p| p.circle > 0.0) {
            self.draw_circle(canvas, self.texel(place.at, size), place.circle / metres);
        }
        if let Some(goal) = self.goal {
            if !self.places.iter().any(|p| p.asked && p.at.distance(goal) < 12.0) {
                let at = self.texel(goal, size);
                if at.x > 6.0 && at.y > 6.0 && at.x < size.x - 6.0 && at.y < size.y - 6.0 {
                    let beat = (self.now * 5.0).sin() > 0.0;
                    canvas.diamond(at, 6, INK);
                    canvas.diamond(at, if beat { 5 } else { 4 }, ASKED);
                } else {
                    self.draw_edge_arrow(canvas, at, size, ASKED);
                }
            }
        }
        // the pins, the one picked and the one under the pointer last
        let mut order: Vec<&SheetPlace> = self.places.iter().collect();
        order.sort_by_key(|p| (p.selected, p.hovered));
        for place in order {
            let tip = self.texel(place.at, size);
            if tip.x < -8.0 || tip.y < -4.0 || tip.x > size.x + 8.0 || tip.y > size.y + PIN_LIFT + 8.0 {
                continue;
            }
            self.draw_pin(canvas, place, tip);
        }
        // the player, red, on top of everything; at the edge of the sheet when they are off it
        let me = self.texel(self.eye, size);
        let way = Vec2::new(self.heading.sin(), self.heading.cos());
        if me.x > 4.0 && me.y > 4.0 && me.x < size.x - 4.0 && me.y < size.y - 4.0 {
            canvas.dot(me, 7.0, INK);
            canvas.dot(me, 5.5, HERO);
            canvas.arrow(me, way, 9.0, INK);
            canvas.arrow(me, way, 6.5, FOE);
        } else {
            self.draw_edge_arrow(canvas, me, size, FOE);
        }
        self.draw_rose(canvas, Vec2::new(size.x - 26.0, 30.0));
    }

    fn draw_pin(&self, canvas: &mut Canvas, place: &SheetPlace, tip: Vec2) {
        let plate = (tip - Vec2::new(0.0, PIN_LIFT)).floor();
        let frame = if place.selected || place.hovered {
            GOLD
        } else if place.asked {
            ASKED
        } else if place.kind == "secret" {
            RUMOUR
        } else if place.state <= HEARD {
            HEARD_OF
        } else {
            TRADE
        };
        // the stalk: a pin that goes into the paper
        let (tx, ty) = (tip.x.floor() as i32, tip.y.floor() as i32);
        for y in (plate.y as i32 + PIN_HALF)..=ty {
            canvas.put(tx, y, INK);
        }
        canvas.put(tx, ty + 1, INK);
        // the frame: two texels of the colour inside one of ink
        let (cx, cy) = (plate.x as i32, plate.y as i32);
        let heard = place.state <= HEARD && !place.selected && !place.hovered;
        for y in -PIN_HALF..=PIN_HALF {
            for x in -PIN_HALF..=PIN_HALF {
                let edge = x.abs().max(y.abs());
                if x.abs() == PIN_HALF && y.abs() == PIN_HALF {
                    continue;
                }
                if edge == PIN_HALF {
                    canvas.put(cx + x, cy + y, INK);
                } else if edge >= PIN_HALF - 2 {
                    canvas.put(cx + x, cy + y, if !heard || (x + y).rem_euclid(2) == 0 { frame } else { PLATE });
                }
            }
        }
        canvas.icon(plate, place.kind, place.state, false, 1);
    }

    /// A ring of dashes: what a rumour says (somewhere within this circle).
    fn draw_circle(&self, canvas: &mut Canvas, centre: Vec2, radius: f32) {
        if radius < 3.0 {
            return;
        }
        let steps = (radius * std::f32::consts::TAU / 1.4) as i32;
        for k in 0..steps {
            if (k / 4) % 2 != 0 {
                continue;
            }
            let a = k as f32 * std::f32::consts::TAU / steps as f32;
            let at = centre + Vec2::from_angle(a) * radius;
            canvas.put(at.x.round() as i32, at.y.round() as i32, RUMOUR);
            canvas.put(at.x.round() as i32 + 1, at.y.round() as i32, INK);
        }
    }

    /// Dots at equal distances along the way, counted from the goal so they stand still on the ground.
    fn draw_route(&self, canvas: &mut Canvas, size: Vec2, metres: f32) {
        let step = metres * 6.0;
        let mut left = step;
        for pair in self.route.windows(2).rev() {
            let (from, to) = (pair[1], pair[0]);
            let length = from.distance(to);
            while left <= length {
                let at = self.texel(from.lerp(to, left / length.max(1e-4)), size);
                canvas.dot(at, 1.3, INK);
                canvas.dot(at, 0.6, HERO);
                left += step;
            }
            left -= length;
        }
    }

    /// Something is off the sheet: a triangle on its edge that points that way.
    fn draw_edge_arrow(&self, canvas: &mut Canvas, at: Vec2, size: Vec2, colour: Colour) {
        let middle = size * 0.5;
        let way = (at - middle).normalize_or_zero();
        if way == Vec2::ZERO {
            return;
        }
        let k = ((middle.x - 12.0) / way.x.abs().max(1e-4)).min((middle.y - 12.0) / way.y.abs().max(1e-4));
        let spot = middle + way * k;
        canvas.arrow(spot, way, 10.0, INK);
        canvas.arrow(spot, way, 7.0, colour);
    }

    /// The rose: two crossed lines, a point to the north and the letter.
    fn draw_rose(&self, canvas: &mut Canvas, at: Vec2) {
        let (cx, cy) = (at.x as i32, at.y as i32);
        for i in -11..=11 {
            canvas.put(cx + i, cy, INK);
            canvas.put(cx, cy + i, INK);
        }
        canvas.diamond(Vec2::new(at.x, at.y - 5.0), 5, INK);
        canvas.diamond(Vec2::new(at.x, at.y - 5.0), 3, FOE);
        canvas.dot(at, 2.0, INK);
        let (rows, _) = &LETTERS[0];
        for (j, row) in rows.iter().enumerate() {
            for (i, _) in row.bytes().enumerate().filter(|b| b.1 == b'#') {
                canvas.put(cx - 2 + i as i32, cy - 21 + j as i32, INK);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture() -> MapPicture {
        // a flat green square of 200 m, 1 texel to the metre, with its corner at (-100, -100)
        MapPicture { width: 200, height: 200, corner: Vec2::splat(-100.0), texels_per_metre: 1.0, colours: vec![[40, 120, 40]; 200 * 200] }
    }

    fn sheet<'a>(picture: &'a MapPicture, places: &'a [SheetPlace<'a>], look: Vec2, reach: f32) -> Sheet<'a> {
        Sheet { picture, eye: Vec2::ZERO, look, reach, heading: 0.0, places, goal: None, route: &[], now: 0.0 }
    }

    fn pixel(canvas: &Canvas, x: i32, y: i32) -> [u8; 4] {
        let at = ((y * canvas.side + x) * 4) as usize;
        [canvas.data[at], canvas.data[at + 1], canvas.data[at + 2], canvas.data[at + 3]]
    }

    #[test]
    fn the_sheet_and_the_world_map_back_and_forth() {
        let size = Vec2::new(360.0, 216.0);
        let look = Vec2::new(30.0, -20.0);
        let texel = sheet_texel(Vec2::new(55.0, 10.0), size, look, 100.0);
        let back = sheet_world(texel, size, look, 100.0);
        assert!((back - Vec2::new(55.0, 10.0)).length() < 0.01, "{back}");
        // the middle of the sheet is where it looks, and reach is metres from the middle to the top
        assert!((sheet_world(size * 0.5, size, look, 100.0) - look).length() < 0.01);
        assert!((sheet_world(Vec2::new(180.0, 0.0), size, look, 100.0).y - (look.y - 100.0)).abs() < 0.01);
    }

    #[test]
    fn the_sheet_is_a_rectangle_and_draws_ground_where_the_world_is_and_paper_where_it_is_not() {
        let picture = picture();
        let mut canvas = Canvas::rect(360, 216);
        assert_eq!((canvas.side, canvas.high), (360, 216));
        // looking at the middle of the world, 50 m to the top: the sheet is 100 m high and 166 m wide, all inside the ground
        sheet(&picture, &[], Vec2::ZERO, 50.0).draw(&mut canvas, None);
        let ground = pixel(&canvas, 180, 100);
        assert_eq!(ground[3], 255);
        assert!(ground[1] > ground[0], "green ground in the middle: {ground:?}");
        // looking far outside the world there is only paper (no green)
        let mut far = Canvas::rect(360, 216);
        sheet(&picture, &[], Vec2::new(900.0, 900.0), 50.0).draw(&mut far, None);
        let paper = pixel(&far, 180, 100);
        assert!(paper[0] >= paper[1], "paper, not ground: {paper:?}");
    }

    #[test]
    fn a_pin_changes_the_texels_round_it_and_a_hovered_one_looks_different() {
        let picture = picture();
        let place = |hovered: bool, selected: bool| SheetPlace { at: Vec2::new(10.0, 10.0), kind: "smithy", state: 2, hovered, selected, asked: false, circle: 0.0 };
        let mut plain = Canvas::rect(360, 216);
        let mut empty = Canvas::rect(360, 216);
        let places = [place(false, false)];
        sheet(&picture, &places, Vec2::ZERO, 50.0).draw(&mut plain, None);
        sheet(&picture, &[], Vec2::ZERO, 50.0).draw(&mut empty, None);
        assert_ne!(plain.data, empty.data, "the pin is drawn");
        let mut picked = Canvas::rect(360, 216);
        let chosen = [place(false, true)];
        sheet(&picture, &chosen, Vec2::ZERO, 50.0).draw(&mut picked, None);
        assert_ne!(picked.data, plain.data, "the one picked from the list is gold");
    }

    #[test]
    fn a_rumour_draws_a_circle_and_a_place_off_the_sheet_draws_nothing_on_it() {
        let picture = picture();
        let rumour = [SheetPlace { at: Vec2::new(0.0, 0.0), kind: "secret", state: 1, hovered: false, selected: false, asked: false, circle: 30.0 }];
        let mut with = Canvas::rect(360, 216);
        let mut without = Canvas::rect(360, 216);
        sheet(&picture, &rumour, Vec2::ZERO, 50.0).draw(&mut with, None);
        let nothing = [SheetPlace { circle: 0.0, state: 0, ..SheetPlace { at: Vec2::new(5000.0, 5000.0), kind: "secret", state: 1, hovered: false, selected: false, asked: false, circle: 0.0 } }];
        sheet(&picture, &nothing, Vec2::ZERO, 50.0).draw(&mut without, None);
        let mut empty = Canvas::rect(360, 216);
        sheet(&picture, &[], Vec2::ZERO, 50.0).draw(&mut empty, None);
        assert_ne!(with.data, empty.data, "the circle of the rumour is on the sheet");
        assert_eq!(without.data, empty.data, "a place far off the sheet leaves it as it was");
    }
}
