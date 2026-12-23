//! A map that starts blank: what the player has seen stays on it.
//!
//! A game turns the fog on (`minimap::fog(true)`). Then the ground shows only
//!
//! * where the player sees now: a disc of `eye` metres round the middle of the map,
//! * what the player has seen before: the squares of [`CELL`] metres whose middle came into the eye (they never fade), and
//! * what a sheet in the bag draws: a disc round each place of the sheet, shifted by the error of whoever drew it (`fix_area`).
//!
//! The rest is paper. What is known goes to the save as short text (`MapKnown::save`, `minimap::known_save`) and comes back with `load`.
use bevy::math::{IVec2, Vec2};
use bevy::prelude::*;

use crate::MapPicture;

/// Metres a side of the squares the map remembers.
pub const CELL: f32 = 8.0;
/// Metres a side of the squares that say which sheet draws a place (a sheet is a disc, so these are finer).
const SHEET_CELL: f32 = 2.0;

/// A disc that a sheet draws: round `centre` (the place), `radius` metres. The ground inside shows `shift` metres away from where it lies, as the mapmaker believed it.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    pub id: String,
    pub centre: Vec2,
    pub radius: f32,
    pub shift: Vec2,
}

#[derive(Default)]
struct Grid {
    /// The cell (x, z) of the corner with the smallest x and z.
    origin: IVec2,
    wide: i32,
    high: i32,
    bits: Vec<u64>,
    /// Which area covers a square of `SHEET_CELL` metres: 0 none, else the index plus one.
    sheet: Vec<u16>,
}

impl Grid {
    fn at(&self, cell: IVec2) -> Option<usize> {
        let c = cell - self.origin;
        (c.x >= 0 && c.y >= 0 && c.x < self.wide && c.y < self.high).then(|| (c.y * self.wide + c.x) as usize)
    }

    fn get(&self, cell: IVec2) -> bool {
        self.at(cell).is_some_and(|i| self.bits[i / 64] >> (i % 64) & 1 == 1)
    }

    fn set(&mut self, cell: IVec2) -> bool {
        let Some(i) = self.at(cell) else { return false };
        let (word, bit) = (i / 64, 1u64 << (i % 64));
        let new = self.bits[word] & bit == 0;
        self.bits[word] |= bit;
        new
    }
}

/// What the map knows of the ground.
#[derive(Resource)]
pub struct MapKnown {
    /// The map starts blank. Off, the whole ground shows (the default).
    pub fog: bool,
    /// Metres the player sees round them.
    pub eye: f32,
    /// Goes up whenever a square is learned: a game saves when it does.
    pub version: u32,
    grid: Option<Grid>,
    count: usize,
    areas: Vec<Area>,
    dirty: bool,
    /// What a save said before the map had its size.
    pending: String,
}

impl Default for MapKnown {
    fn default() -> Self {
        MapKnown { fog: false, eye: 25.0, version: 0, grid: None, count: 0, areas: vec![], dirty: false, pending: String::new() }
    }
}

fn cell_of(p: Vec2) -> IVec2 {
    IVec2::new((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32)
}

impl MapKnown {
    /// Gives the map the size of the ground (the squares from `corner`, `extent` metres across). Done by the package once the ground picture exists.
    pub fn fit(&mut self, corner: Vec2, extent: Vec2) {
        let (from, to) = (cell_of(corner), cell_of(corner + extent) + IVec2::ONE);
        if self.grid.as_ref().is_some_and(|g| g.origin == from && g.wide == to.x - from.x && g.high == to.y - from.y) {
            return;
        }
        let (wide, high) = (to.x - from.x, to.y - from.y);
        let old = self.grid.take();
        let mut grid = Grid { origin: from, wide, high, bits: vec![0; (wide * high) as usize / 64 + 1], sheet: vec![0; (wide * high) as usize * 16] };
        self.count = 0;
        if let Some(old) = old {
            for z in 0..old.high {
                for x in 0..old.wide {
                    let cell = old.origin + IVec2::new(x, z);
                    if old.get(cell) && grid.set(cell) {
                        self.count += 1;
                    }
                }
            }
        }
        self.grid = Some(grid);
        let pending = std::mem::take(&mut self.pending);
        if !pending.is_empty() {
            self.load(&pending);
        }
        self.dirty = true;
        self.version += 1;
    }

    pub fn is_fitted(&self) -> bool {
        self.grid.is_some()
    }

    /// Squares seen so far.
    pub fn count(&self) -> usize {
        self.count
    }

    /// Learns the squares whose middle lies within `radius` of `centre`. Returns how many were new.
    pub fn see(&mut self, centre: Vec2, radius: f32) -> usize {
        let Some(grid) = self.grid.as_mut() else { return 0 };
        let (lo, hi) = (cell_of(centre - Vec2::splat(radius)), cell_of(centre + Vec2::splat(radius)));
        let mut new = 0;
        for z in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let middle = (Vec2::new(x as f32, z as f32) + 0.5) * CELL;
                if middle.distance_squared(centre) <= radius * radius && grid.set(IVec2::new(x, z)) {
                    new += 1;
                }
            }
        }
        self.count += new;
        if new > 0 {
            self.version += 1;
        }
        new
    }

    /// Is the square of this point learned?
    pub fn remembers(&self, p: Vec2) -> bool {
        self.grid.as_ref().is_some_and(|g| g.get(cell_of(p)))
    }

    /// What the ground at `p` shows to a player standing at `from`: `None` is paper; `Some(shift)` is ground, `shift` metres away from where it lies
    /// (zero for what the player sees or has seen, the error of the sheet for what a sheet draws).
    pub fn sees(&self, p: Vec2, from: Vec2) -> Option<Vec2> {
        if from.distance_squared(p) <= self.eye * self.eye {
            return Some(Vec2::ZERO);
        }
        let grid = self.grid.as_ref()?;
        if grid.get(cell_of(p)) {
            return Some(Vec2::ZERO);
        }
        let c = ((p - grid.origin.as_vec2() * CELL) / SHEET_CELL).floor().as_ivec2();
        let per = (CELL / SHEET_CELL) as i32;
        let (w, h) = (grid.wide * per, grid.high * per);
        if c.x < 0 || c.y < 0 || c.x >= w || c.y >= h {
            return None;
        }
        match grid.sheet[(c.y * w + c.x) as usize] {
            0 => None,
            n => self.areas.get(n as usize - 1).map(|a| a.shift),
        }
    }

    /// Forgets everything seen (a new character).
    pub fn forget(&mut self) {
        if let Some(g) = self.grid.as_mut() {
            g.bits.fill(0);
        }
        self.count = 0;
        self.pending.clear();
        self.version += 1;
    }

    // ---- sheets

    /// A sheet draws the ground round a place. The same `id` again replaces it.
    pub fn fix_area(&mut self, id: &str, centre: Vec2, radius: f32, shift: Vec2) {
        let area = Area { id: id.into(), centre, radius, shift };
        match self.areas.iter_mut().find(|a| a.id == id) {
            Some(a) if *a == area => return,
            Some(a) => *a = area,
            None => self.areas.push(area),
        }
        self.dirty = true;
    }

    pub fn drop_area(&mut self, id: &str) {
        let before = self.areas.len();
        self.areas.retain(|a| a.id != id);
        self.dirty |= self.areas.len() != before;
    }

    pub fn clear_areas(&mut self) {
        self.dirty |= !self.areas.is_empty();
        self.areas.clear();
    }

    pub fn areas(&self) -> &[Area] {
        &self.areas
    }

    /// Paints the squares that say which sheet covers them, if the areas changed.
    pub fn settle(&mut self) {
        if !self.dirty {
            return;
        }
        let Some(grid) = self.grid.as_mut() else { return };
        self.dirty = false;
        grid.sheet.fill(0);
        let per = (CELL / SHEET_CELL) as i32;
        let (w, h) = (grid.wide * per, grid.high * per);
        let corner = grid.origin.as_vec2() * CELL;
        for (i, area) in self.areas.iter().enumerate().take(u16::MAX as usize - 1) {
            let at = area.centre + area.shift;
            let lo = ((at - Vec2::splat(area.radius) - corner) / SHEET_CELL).floor().as_ivec2();
            let hi = ((at + Vec2::splat(area.radius) - corner) / SHEET_CELL).floor().as_ivec2();
            for z in lo.y.max(0)..=hi.y.min(h - 1) {
                for x in lo.x.max(0)..=hi.x.min(w - 1) {
                    let middle = (Vec2::new(x as f32, z as f32) + 0.5) * SHEET_CELL + corner;
                    if middle.distance_squared(at) <= area.radius * area.radius {
                        grid.sheet[(z * w + x) as usize] = i as u16 + 1;
                    }
                }
            }
        }
    }

    // ---- the save

    /// What is learned, as text: a row of squares per `z:`, each run `x+length`, rows joined with `;` (`-3:10+4,20+1;5:0+9`).
    pub fn save(&self) -> String {
        let Some(g) = self.grid.as_ref() else { return self.pending.clone() };
        let mut rows = vec![];
        for z in 0..g.high {
            let mut runs: Vec<String> = vec![];
            let mut x = 0;
            while x < g.wide {
                if g.get(g.origin + IVec2::new(x, z)) {
                    let start = x;
                    while x < g.wide && g.get(g.origin + IVec2::new(x, z)) {
                        x += 1;
                    }
                    runs.push(format!("{}+{}", g.origin.x + start, x - start));
                } else {
                    x += 1;
                }
            }
            if !runs.is_empty() {
                rows.push(format!("{}:{}", g.origin.y + z, runs.join(",")));
            }
        }
        rows.join(";")
    }

    /// Takes what `save` wrote. What is learned now stays learned; a square outside the ground is dropped.
    pub fn load(&mut self, text: &str) {
        let Some(grid) = self.grid.as_mut() else {
            if !text.is_empty() {
                if !self.pending.is_empty() {
                    self.pending.push(';');
                }
                self.pending.push_str(text);
            }
            return;
        };
        let mut new = 0;
        for row in text.split(';').filter(|r| !r.is_empty()) {
            let Some((z, runs)) = row.split_once(':') else { continue };
            let Ok(z) = z.parse::<i32>() else { continue };
            for run in runs.split(',') {
                let Some((x, len)) = run.split_once('+') else { continue };
                let (Ok(x), Ok(len)) = (x.parse::<i32>(), len.parse::<i32>()) else { continue };
                for x in x..x + len.clamp(0, 4096) {
                    if grid.set(IVec2::new(x, z)) {
                        new += 1;
                    }
                }
            }
        }
        self.count += new;
        if new > 0 {
            self.version += 1;
        }
    }
}

/// Gives the map the size of the ground picture once there is one.
pub fn fit_to_picture(picture: Res<MapPicture>, mut known: ResMut<MapKnown>) {
    if picture.width == 0 || picture.texels_per_metre <= 0.0 {
        return;
    }
    if !known.fog && !known.is_fitted() && known.pending.is_empty() {
        return;
    }
    let extent = Vec2::new(picture.width as f32, picture.height as f32) / picture.texels_per_metre;
    known.fit(picture.corner, extent);
}

/// The player sees the ground round them; sheets settle.
pub fn look_round(view: Res<crate::MapView>, mut known: ResMut<MapKnown>) {
    if !known.fog {
        return;
    }
    let (centre, eye) = (view.centre.xz(), known.eye);
    known.see(centre, eye);
    known.settle();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> MapKnown {
        let mut known = MapKnown { fog: true, ..Default::default() };
        known.fit(Vec2::splat(-696.0), Vec2::splat(1392.0));
        known
    }

    #[test]
    fn nothing_is_known_until_the_player_looks() {
        let known = world();
        assert_eq!(known.count(), 0);
        assert_eq!(known.sees(Vec2::new(100.0, 100.0), Vec2::ZERO), None);
        assert_eq!(known.sees(Vec2::new(10.0, 10.0), Vec2::ZERO), Some(Vec2::ZERO), "what is in the eye is ground");
    }

    #[test]
    fn a_look_of_25_metres_learns_about_31_squares_and_they_stay() {
        let mut known = world();
        let new = known.see(Vec2::new(-26.9, 25.0), 25.0);
        assert!((28..=34).contains(&new), "{new}");
        assert_eq!(known.count(), new);
        // far from there the squares are still ground: nothing fades
        assert_eq!(known.sees(Vec2::new(-26.9, 25.0), Vec2::new(500.0, 500.0)), Some(Vec2::ZERO));
        assert_eq!(known.see(Vec2::new(-26.9, 25.0), 25.0), 0, "the same look is no news");
    }

    #[test]
    fn a_sheet_draws_a_disc_shifted_by_its_error_and_the_seen_ground_wins() {
        let mut known = world();
        known.fix_area("smithy.0", Vec2::new(100.0, 0.0), 60.0, Vec2::new(16.0, 0.0));
        known.settle();
        // the disc stands 16 m to the side of the place, and shows ground from 16 m the other way
        assert_eq!(known.sees(Vec2::new(170.0, 0.0), Vec2::new(-400.0, 0.0)), Some(Vec2::new(16.0, 0.0)));
        assert_eq!(known.sees(Vec2::new(50.0, 0.0), Vec2::new(-400.0, 0.0)), None, "outside the shifted disc");
        // a square the player has seen shows true
        known.see(Vec2::new(170.0, 0.0), 10.0);
        assert_eq!(known.sees(Vec2::new(170.0, 0.0), Vec2::new(-400.0, 0.0)), Some(Vec2::ZERO));
        // the sheet leaves the bag: its ground goes, what was seen stays
        known.clear_areas();
        known.settle();
        assert_eq!(known.sees(Vec2::new(190.0, 20.0), Vec2::new(-400.0, 0.0)), None);
        assert_eq!(known.sees(Vec2::new(170.0, 0.0), Vec2::new(-400.0, 0.0)), Some(Vec2::ZERO));
    }

    #[test]
    fn what_is_known_goes_to_the_save_and_comes_back_even_before_the_map_has_its_size() {
        let mut known = world();
        known.see(Vec2::new(-26.9, 25.0), 25.0);
        known.see(Vec2::new(300.0, -200.0), 40.0);
        let text = known.save();
        assert!(text.len() < 2000, "{} bytes", text.len());
        let mut other = MapKnown { fog: true, ..Default::default() };
        other.load(&text);
        assert_eq!(other.count(), 0);
        other.fit(Vec2::splat(-696.0), Vec2::splat(1392.0));
        assert_eq!(other.count(), known.count());
        assert_eq!(other.save(), text);
        other.forget();
        assert_eq!(other.count(), 0);
        assert_eq!(other.save(), "");
    }
}
