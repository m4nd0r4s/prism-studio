//! The street graph and the shortest path through it (A*).
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

#[derive(Default)]
pub struct Streets {
    pub nodes: Vec<[f32; 2]>,
    pub links: Vec<Vec<u32>>,
    cells: HashMap<(i32, i32), Vec<u32>>,
}

const CELL: f32 = 16.0;

#[derive(PartialEq)]
struct Item(f32, u32);
impl Eq for Item {}
impl PartialOrd for Item {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Item {
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.total_cmp(&self.0)
    }
}

impl Streets {
    pub fn new(nodes: Vec<[f32; 2]>, links: Vec<Vec<u32>>) -> Self {
        let mut cells: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        // a corner without streets leads nowhere
        for (i, p) in nodes.iter().enumerate().filter(|n| links.get(n.0).is_some_and(|l| !l.is_empty())) {
            cells.entry(((p[0] / CELL).floor() as i32, (p[1] / CELL).floor() as i32)).or_default().push(i as u32);
        }
        Streets { nodes, links, cells }
    }

    fn d(&self, a: u32, b: u32) -> f32 {
        let (a, b) = (self.nodes[a as usize], self.nodes[b as usize]);
        (a[0] - b[0]).hypot(a[1] - b[1])
    }

    pub fn nearest(&self, x: f32, z: f32) -> Option<u32> {
        let (cx, cz) = ((x / CELL).floor() as i32, (z / CELL).floor() as i32);
        let mut m: Option<(f32, u32)> = None;
        for r in 0..60i32 {
            for i in -r..=r {
                for j in -r..=r {
                    if i.abs().max(j.abs()) != r {
                        continue;
                    }
                    for &n in self.cells.get(&(cx + i, cz + j)).into_iter().flatten() {
                        let p = self.nodes[n as usize];
                        let d = (p[0] - x).hypot(p[1] - z);
                        if m.is_none_or(|(w, _)| d < w) {
                            m = Some((d, n));
                        }
                    }
                }
            }
            // stop only when no cell further out can win
            if m.is_some_and(|(w, _)| w <= r as f32 * CELL) {
                break;
            }
        }
        m.map(|q| q.1)
    }

    /// The way from one point to another by the streets; with no link, straight.
    pub fn path(&self, from: [f32; 2], to: [f32; 2]) -> Vec<[f32; 2]> {
        if (from[0] - to[0]).hypot(from[1] - to[1]) < 6.0 {
            return vec![from, to];
        }
        let (Some(a), Some(b)) = (self.nearest(from[0], from[1]), self.nearest(to[0], to[1])) else { return vec![from, to] };
        let n = self.nodes.len();
        let (mut g, mut parent) = (vec![f32::MAX; n], vec![u32::MAX; n]);
        let mut h = BinaryHeap::from([Item(self.d(a, b), a)]);
        g[a as usize] = 0.0;
        while let Some(Item(f, i)) = h.pop() {
            if i == b {
                break;
            }
            let gi = g[i as usize];
            if f > gi + self.d(i, b) + 1e-3 {
                continue;
            }
            for &j in &self.links[i as usize] {
                let q = gi + self.d(i, j);
                if q < g[j as usize] {
                    g[j as usize] = q;
                    parent[j as usize] = i;
                    h.push(Item(q + self.d(j, b), j));
                }
            }
        }
        let mut p = vec![to];
        if a == b || parent[b as usize] != u32::MAX {
            let mut k = b;
            loop {
                p.push(self.nodes[k as usize]);
                if k == a {
                    break;
                }
                k = parent[k as usize];
            }
        }
        p.push(from);
        p.reverse();
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_round_the_block() {
        // a square without the direct side between 0 and 3
        let r = Streets::new(vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]], vec![vec![1], vec![0, 2], vec![1, 3], vec![2]]);
        let c = r.path([0.0, -1.0], [0.0, 21.0]);
        assert_eq!(c.len(), 6);
        assert_eq!(c[2], [20.0, 0.0]);
    }

    #[test]
    fn a_lonely_corner_does_not_break_the_way() {
        let r = Streets::new(vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [24.0, 30.0]], vec![vec![1], vec![0, 2], vec![1], vec![]]);
        assert_eq!(r.path([0.0, -1.0], [24.0, 31.0]), [[0.0, -1.0], [0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [24.0, 31.0]]);
    }
}
