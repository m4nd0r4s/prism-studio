//! Obstacles: turned rectangles on the ground. A body is a circle that slides around them.
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blocker {
    pub x: f32,
    pub z: f32,
    /// turn around the vertical axis, as in the world (front = +z)
    pub turn: f32,
    pub width: f32,
    pub depth: f32,
}

const CELL: f32 = 8.0;

#[derive(Default, Clone)]
pub struct Obstacles {
    pub list: Vec<Blocker>,
    cells: HashMap<(i32, i32), Vec<u32>>,
    /// distance from the centre nobody walks past
    pub limit: f32,
}

fn cel(v: f32) -> i32 {
    (v / CELL).floor() as i32
}

impl Obstacles {
    pub fn new(list: Vec<Blocker>, limit: f32) -> Self {
        let mut s = Obstacles { list: Vec::new(), cells: HashMap::new(), limit };
        list.into_iter().for_each(|b| s.put(b));
        s
    }

    pub fn put(&mut self, b: Blocker) {
        let i = self.list.len() as u32;
        let r = (b.width * 0.5).hypot(b.depth * 0.5) + 1.0;
        for cx in cel(b.x - r)..=cel(b.x + r) {
            for cz in cel(b.z - r)..=cel(b.z + r) {
                self.cells.entry((cx, cz)).or_default().push(i);
            }
        }
        self.list.push(b);
    }

    /// Takes away the obstacle put down as `b` (the same place, turn and size). Whether there was one.
    pub fn remove(&mut self, b: &Blocker) -> bool {
        let same = |o: &Blocker| o.x == b.x && o.z == b.z && o.turn == b.turn && o.width == b.width && o.depth == b.depth;
        let Some(at) = self.list.iter().position(same) else { return false };
        let mut kept = std::mem::take(&mut self.list);
        kept.remove(at);
        *self = Obstacles::new(kept, self.limit);
        true
    }

    /// How many obstacles there are.
    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Takes away every obstacle that stands within `r` metres of a point (the trees of the clearing where the mine is built). How many went.
    pub fn clear_circle(&mut self, x: f32, z: f32, r: f32) -> usize {
        let before = self.list.len();
        let kept: Vec<Blocker> = self.list.iter().filter(|b| (b.x - x).hypot(b.z - z) > r).cloned().collect();
        let gone = before - kept.len();
        if gone > 0 {
            *self = Obstacles::new(kept, self.limit);
        }
        gone
    }

    /// Where to push a circle that got into an obstacle (none when free).
    fn push_out(&self, x: f32, z: f32, radius: f32) -> Option<(f32, f32)> {
        let mut worst = (0.0f32, None);
        for &i in self.cells.get(&(cel(x), cel(z)))?.iter() {
            let b = &self.list[i as usize];
            let (s, c) = b.turn.sin_cos();
            let (dx, dz) = (x - b.x, z - b.z);
            // into the rectangle's frame
            let (lx, lz) = (dx * c - dz * s, dx * s + dz * c);
            let (hx, hz) = (b.width * 0.5, b.depth * 0.5);
            let (qx, qz) = (lx.clamp(-hx, hx), lz.clamp(-hz, hz));
            let (ex, ez) = (lx - qx, lz - qz);
            let d = ex.hypot(ez);
            let (px, pz, depth) = if d > 1e-5 {
                if d >= radius {
                    continue;
                }
                (ex / d * (radius - d), ez / d * (radius - d), radius - d)
            } else {
                // centre inside: leave by the closest side
                let (fx, fz) = (hx - lx.abs(), hz - lz.abs());
                if fx < fz { (lx.signum() * (fx + radius), 0.0, fx + radius) } else { (0.0, lz.signum() * (fz + radius), fz + radius) }
            };
            if depth > worst.0 {
                worst = (depth, Some((px * c + pz * s, -px * s + pz * c)));
            }
        }
        worst.1
    }

    pub fn is_free(&self, x: f32, z: f32, radius: f32) -> bool {
        self.push_out(x, z, radius).is_none()
    }

    /// Walks (dx, dz) from (x, z) in short steps, sliding along whatever it meets.
    pub fn walk(&self, x: f32, z: f32, dx: f32, dz: f32, radius: f32) -> (f32, f32) {
        let steps = ((dx.hypot(dz) / (radius * 0.5)).ceil() as i32).clamp(1, 64);
        let (mut x, mut z) = (x, z);
        for _ in 0..steps {
            let (ax, az) = (x, z);
            x += dx / steps as f32;
            z += dz / steps as f32;
            for _ in 0..4 {
                let Some((px, pz)) = self.push_out(x, z, radius) else { break };
                x += px;
                z += pz;
            }
            // dead corner: stay put
            if self.push_out(x, z, radius * 0.9).is_some() {
                (x, z) = (ax, az);
                break;
            }
            let d = x.hypot(z);
            if d > self.limit {
                x *= self.limit / d;
                z *= self.limit / d;
            }
        }
        (x, z)
    }

    /// The free point closest to (x, z).
    pub fn nearest_free(&self, x: f32, z: f32, radius: f32) -> (f32, f32) {
        for i in 0..4000 {
            let (a, r) = (i as f32 * 2.399963, 0.12 * (i as f32).sqrt() * 2.0);
            let (px, pz) = (x + a.sin() * r, z + a.cos() * r);
            if self.is_free(px, pz, radius) {
                return (px, pz);
            }
        }
        (x, z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn house() -> Obstacles {
        Obstacles::new(vec![Blocker { x: 0.0, z: 5.0, turn: 0.5, width: 6.0, depth: 4.0 }], 100.0)
    }

    #[test]
    fn does_not_cross_walls() {
        let o = house();
        let (mut x, mut z) = (0.0, 0.0);
        for _ in 0..600 {
            (x, z) = o.walk(x, z, 0.0, 0.08, 0.3);
            assert!(o.is_free(x, z, 0.28), "{x} {z}");
        }
        // slid around and went on
        assert!(z > 9.0, "{x} {z}");
    }

    #[test]
    fn huge_step_does_not_tunnel() {
        let o = house();
        let (x, z) = o.walk(0.0, 0.0, 0.0, 4.0, 0.3);
        assert!(o.is_free(x, z, 0.28) && z < 4.5, "{x} {z}");
    }

    #[test]
    fn a_blocker_can_be_taken_away_again() {
        let mut o = house();
        let b = Blocker { x: 0.0, z: 5.0, turn: 0.5, width: 6.0, depth: 4.0 };
        assert!(!o.is_free(0.0, 5.0, 0.3));
        assert!(o.remove(&b));
        assert!(o.is_free(0.0, 5.0, 0.3) && o.is_empty());
        assert!(!o.remove(&b), "nothing left to remove");
    }

    #[test]
    fn city_limit() {
        let o = house();
        let (x, z) = o.walk(99.0, 0.0, 10.0, 0.0, 0.3);
        assert!(x.hypot(z) <= 100.01);
    }
}
