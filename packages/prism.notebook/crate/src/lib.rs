//! `prism.notebook`: a runtime package. It adds
//!
//! * [`Notebook`], the model of a book with tabs: sections, spreads of two pages, which spread is shown, and the page turn as a queue of single flips
//!   (one leaf after the other, faster the farther the jump),
//! * the layout of the book in texels and the hit test of a point on it (a tab, the left page, the right page),
//! * the pictures of its parts ([`draw_page`], [`draw_leather`], [`draw_tab`]) to be drawn on [`prism_sheets::Sheet`]s, and
//! * the Gobo module `notebook`.
//!
//! The book does not know where it is drawn: a game builds its leaves, cover and tabs from the sheets (in the world, or flat on the UI) and tells the book where the pointer is.
use std::collections::VecDeque;

use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};
use prism_sheets::Sheets;

mod art;
pub use art::{draw_leather, draw_page, draw_tab, icon_bits};

/// The size of a page in texels, and how far the cover reaches past the pages.
pub const PAGE: (i32, i32) = (180, 260);
pub const COVER: i32 = 14;
/// Tabs on the right edge: the width of one at rest and open, its height and the step between two.
pub const TAB_W: (i32, i32) = (84, 94);
pub const TAB_H: i32 = 33;
pub const TAB_STEP: i32 = 36;

/// Seconds a single leaf takes to turn, alone and when it is one of many in a long jump.
const FLIP_ALONE: f32 = 0.45;
const FLIP_QUICK: f32 = 0.15;
/// Seconds the book takes to open or close.
const OPENING: f32 = 0.28;

/// What is under a point of the book.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Nothing,
    Tab(usize),
    Left,
    Right,
}

pub struct Section {
    pub name: String,
    pub colour: String,
    pub icon: String,
}

struct Spread {
    left: String,
    right: String,
}

/// A leaf turning: from one spread to the next (or the one before).
#[derive(Clone, Copy, Debug)]
pub struct Flip {
    pub from: (usize, usize),
    pub to: (usize, usize),
    pub dir: i32,
    pub t: f32,
    pub seconds: f32,
}

/// What a renderer needs to draw the book now.
pub enum View<'a> {
    Still { left: &'a str, right: &'a str },
    /// A leaf in the air: `angle` goes from 0 (lying on the right) to PI (lying on the left); `front` shows while it lies right, `back` once it lies left.
    Flip { left: &'a str, right: &'a str, front: &'a str, back: &'a str, angle: f32 },
}

#[derive(Resource, Default)]
pub struct Notebook {
    sections: Vec<Section>,
    spreads: Vec<Vec<Spread>>,
    /// The spread that is shown (while a leaf turns, the one it leaves).
    section: usize,
    spread: usize,
    flip: Option<Flip>,
    path: VecDeque<(usize, usize)>,
    open: bool,
    open_t: f32,
    pointer: Option<Vec2>,
}

impl Notebook {
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// Forgets the pages (a game draws them again when what they say changes); the place stays, as far as the pages still reach it.
    pub fn clear(&mut self) {
        self.sections.clear();
        self.spreads.clear();
        self.flip = None;
        self.path.clear();
    }

    pub fn add_section(&mut self, name: &str, colour: &str, icon: &str) -> usize {
        self.sections.push(Section { name: name.into(), colour: colour.into(), icon: icon.into() });
        self.spreads.push(vec![]);
        self.sections.len() - 1
    }

    pub fn add_spread(&mut self, section: usize, left: &str, right: &str) {
        if let Some(list) = self.spreads.get_mut(section) {
            list.push(Spread { left: left.into(), right: right.into() });
        }
    }

    pub fn spread_count(&self, section: usize) -> usize {
        self.spreads.get(section).map_or(0, Vec::len)
    }

    fn flat(&self) -> Vec<(usize, usize)> {
        self.spreads.iter().enumerate().flat_map(|(s, list)| (0..list.len()).map(move |i| (s, i))).collect()
    }

    /// Keeps the place on a page that exists.
    fn settle(&mut self) {
        if self.spreads.is_empty() {
            return;
        }
        self.section = self.section.min(self.spreads.len() - 1);
        self.spread = self.spread.min(self.spread_count(self.section).saturating_sub(1));
    }

    /// The spread being shown (while a leaf turns, the one it leaves).
    pub fn here(&self) -> (usize, usize) {
        (self.section, self.spread)
    }

    /// Where the last turn in the queue ends: the place the book is going to.
    pub fn target(&self) -> (usize, usize) {
        self.path.back().copied().or(self.flip.map(|f| f.to)).unwrap_or((self.section, self.spread))
    }

    /// The section a tab should light: the one the book is going to.
    pub fn section_now(&self) -> usize {
        self.target().0
    }

    pub fn spread_now(&self) -> usize {
        self.target().1
    }

    /// Goes to a place at once, with no leaves turning.
    pub fn jump(&mut self, section: usize, spread: usize) {
        self.flip = None;
        self.path.clear();
        self.section = section;
        self.spread = spread;
        self.settle();
    }

    /// Turns the leaves one by one from where the book is going to, to this spread.
    pub fn go(&mut self, section: usize, spread: usize) {
        let flat = self.flat();
        if flat.is_empty() {
            return;
        }
        let want = flat.iter().position(|p| *p == (section, spread.min(self.spread_count(section).saturating_sub(1)))).unwrap_or(0);
        let from = flat.iter().position(|p| *p == self.target()).unwrap_or(0);
        if want == from {
            return;
        }
        let step: i32 = if want > from { 1 } else { -1 };
        let mut at = from as i32;
        while at != want as i32 {
            at += step;
            self.path.push_back(flat[at as usize]);
        }
    }

    /// Goes to the first spread of a section.
    pub fn go_section(&mut self, section: usize) {
        if section < self.sections.len() && self.spread_count(section) > 0 {
            self.go(section, 0);
        }
    }

    /// One spread on (1) or back (-1), from section to section.
    pub fn turn(&mut self, by: i32) {
        let flat = self.flat();
        if flat.is_empty() {
            return;
        }
        let from = flat.iter().position(|p| *p == self.target()).unwrap_or(0) as i32;
        let to = (from + by).clamp(0, flat.len() as i32 - 1);
        if let Some((s, i)) = flat.get(to as usize).copied() {
            self.go(s, i);
        }
    }

    pub fn set_open(&mut self, on: bool) {
        self.open = on;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// 0 closed, 1 open: the book rises from the bottom of the picture as it opens.
    pub fn open_amount(&self) -> f32 {
        self.open_t
    }

    pub fn flipping(&self) -> bool {
        self.flip.is_some() || !self.path.is_empty()
    }

    pub fn flip(&self) -> Option<&Flip> {
        self.flip.as_ref()
    }

    pub fn set_pointer(&mut self, at: Option<Vec2>) {
        self.pointer = at;
    }

    pub fn hover(&self) -> Hit {
        self.pointer.map_or(Hit::Nothing, |p| hit(p, self.sections.len()))
    }

    /// Where the pointer is on the page under it, in the pixels of the sheet (x to the right, y down from the top), and which page: 0 left, 1 right.
    pub fn pointer_exact(&self) -> Option<(f32, f32)> {
        let p = self.pointer?;
        let side = match self.hover() {
            Hit::Left => 0,
            Hit::Right => 1,
            _ => return None,
        };
        Some((if side == 0 { p.x + PAGE.0 as f32 } else { p.x }, PAGE.1 as f32 / 2.0 - p.y))
    }

    pub fn pointer_on_page(&self) -> Option<(i64, i64, i64)> {
        let p = self.pointer?;
        let side = match self.hover() {
            Hit::Left => 0,
            Hit::Right => 1,
            _ => return None,
        };
        let x = if side == 0 { p.x + PAGE.0 as f32 } else { p.x };
        let y = PAGE.1 as f32 / 2.0 - p.y;
        Some((side, x as i64, y as i64))
    }

    pub fn tick(&mut self, dt: f32) {
        self.settle();
        let wanted = if self.open { 1.0 } else { 0.0 };
        let step = dt / OPENING;
        self.open_t = if self.open_t < wanted { (self.open_t + step).min(wanted) } else { (self.open_t - step).max(wanted) };
        if let Some(f) = &mut self.flip {
            f.t += dt / f.seconds;
            if f.t >= 1.0 {
                (self.section, self.spread) = f.to;
                self.flip = None;
            }
        }
        if self.flip.is_none()
            && let Some(next) = self.path.pop_front()
        {
            let from = (self.section, self.spread);
            let flat = self.flat();
            let (a, b) = (flat.iter().position(|p| *p == from), flat.iter().position(|p| *p == next));
            let dir = match (a, b) {
                (Some(a), Some(b)) if b < a => -1,
                _ => 1,
            };
            // many leaves to turn: each goes quickly
            let seconds = if self.path.is_empty() { FLIP_ALONE } else { FLIP_QUICK };
            self.flip = Some(Flip { from, to: next, dir, t: 0.0, seconds });
        }
    }

    fn sheets_of(&self, at: (usize, usize)) -> (&str, &str) {
        self.spreads.get(at.0).and_then(|l| l.get(at.1)).map_or(("", ""), |s| (s.left.as_str(), s.right.as_str()))
    }

    /// What to draw now.
    pub fn view(&self) -> View<'_> {
        let Some(f) = &self.flip else {
            let (left, right) = self.sheets_of((self.section, self.spread));
            return View::Still { left, right };
        };
        let (from, to) = (self.sheets_of(f.from), self.sheets_of(f.to));
        let t = f.t.clamp(0.0, 1.0);
        let e = if t < 0.5 { 2.0 * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(2) / 2.0 };
        if f.dir > 0 {
            View::Flip { left: from.0, right: to.1, front: from.1, back: to.0, angle: std::f32::consts::PI * e }
        } else {
            View::Flip { left: to.0, right: from.1, front: to.1, back: from.0, angle: std::f32::consts::PI * (1.0 - e) }
        }
    }
}

// ---- the layout: the centre of the book is the middle of its spine, x to the right, y up, in texels

/// Half of the cover: the width and the height.
pub fn cover_half() -> Vec2 {
    Vec2::new((PAGE.0 + COVER) as f32, (PAGE.1 / 2 + COVER) as f32)
}

/// A tab as a rectangle `(x0, y0, x1, y1)`, y up; an open one sticks out farther.
pub fn tab_rect(i: usize, active: bool) -> (f32, f32, f32, f32) {
    let half = cover_half();
    let w = if active { TAB_W.1 } else { TAB_W.0 } as f32;
    let x0 = half.x - 5.0;
    let top = half.y - 26.0 - (i as i32 * TAB_STEP) as f32;
    (x0, top - TAB_H as f32, x0 + w, top)
}

/// What a point of the book is over. A tab is taken by its widest reach.
pub fn hit(p: Vec2, tabs: usize) -> Hit {
    for i in 0..tabs {
        let (x0, y0, x1, y1) = tab_rect(i, true);
        if p.x >= x0 && p.x <= x1 && p.y >= y0 && p.y <= y1 {
            return Hit::Tab(i);
        }
    }
    let (w, h) = (PAGE.0 as f32, PAGE.1 as f32);
    if p.y.abs() <= h / 2.0 {
        if p.x > 0.0 && p.x <= w {
            return Hit::Right;
        }
        if p.x < 0.0 && p.x >= -w {
            return Hit::Left;
        }
    }
    Hit::Nothing
}

// ---- the Gobo module

pub struct NotebookApi;

#[gobo::module(name = "notebook", ctx = HostCtx)]
impl NotebookApi {
    /// Forgets all sections and pages (the place is kept).
    pub fn clear(ctx: &mut HostCtx) {
        ctx.world().resource_mut::<Notebook>().clear();
    }
    /// A section with a tab on the edge: its name, the colour of the tab and its icon (a name: "jobs", "archive", "people", "standing", "me", "skills", "seals", or 49 characters of 0 and 1 for a 7 by 7 picture, or 25 for a 5 by 5 one). Gives its number.
    pub fn section(ctx: &mut HostCtx, name: String, colour: String, icon: String) -> i64 {
        ctx.world().resource_mut::<Notebook>().add_section(&name, &colour, &icon) as i64
    }
    /// A spread of the section: the sheets of its left and right pages.
    pub fn spread(ctx: &mut HostCtx, section: i64, left: String, right: String) {
        ctx.world().resource_mut::<Notebook>().add_spread(section.max(0) as usize, &left, &right);
    }
    pub fn section_count(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<Notebook>().sections.len() as i64
    }
    pub fn spread_count(ctx: &mut HostCtx, section: i64) -> i64 {
        ctx.world().resource::<Notebook>().spread_count(section.max(0) as usize) as i64
    }
    /// A page of the book as a sheet of its own size: clears the sheet of that name and draws the paper on it (`side` 0 left, 1 right) with the number at the foot.
    pub fn blank(ctx: &mut HostCtx, name: String, side: i64, number: i64) {
        let world = ctx.world();
        world.resource_scope(|world, mut sheets: Mut<Sheets>| {
            let font = sheets.font.clone();
            let mut images = world.resource_mut::<Assets<Image>>();
            let sheet = sheets.make(&mut images, &name, PAGE.0 as u32, PAGE.1 as u32);
            draw_page(sheet, side != 0, number as i32, font.as_ref());
        });
    }
    pub fn page_width(_ctx: &mut HostCtx) -> i64 {
        i64::from(PAGE.0)
    }
    pub fn page_height(_ctx: &mut HostCtx) -> i64 {
        i64::from(PAGE.1)
    }
    /// The notebook opens or closes.
    pub fn open(ctx: &mut HostCtx, on: bool) {
        ctx.world().resource_mut::<Notebook>().set_open(on);
    }
    pub fn is_open(ctx: &mut HostCtx) -> bool {
        ctx.world().resource::<Notebook>().is_open()
    }
    /// The section whose tab is lit (where the book is going), and the spread of it.
    pub fn section_now(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<Notebook>().section_now() as i64
    }
    pub fn spread_now(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<Notebook>().spread_now() as i64
    }
    /// Turns the leaves, one after the other, to a spread; to the first spread of a section; one spread on (1) or back (-1).
    pub fn go(ctx: &mut HostCtx, section: i64, spread: i64) {
        ctx.world().resource_mut::<Notebook>().go(section.max(0) as usize, spread.max(0) as usize);
    }
    pub fn go_section(ctx: &mut HostCtx, section: i64) {
        ctx.world().resource_mut::<Notebook>().go_section(section.max(0) as usize);
    }
    pub fn turn(ctx: &mut HostCtx, by: i64) {
        ctx.world().resource_mut::<Notebook>().turn(by.clamp(-1, 1) as i32);
    }
    /// Opens at a place at once, no leaves turning.
    pub fn jump(ctx: &mut HostCtx, section: i64, spread: i64) {
        ctx.world().resource_mut::<Notebook>().jump(section.max(0) as usize, spread.max(0) as usize);
    }
    /// Is a leaf turning (or are some waiting to)?
    pub fn flipping(ctx: &mut HostCtx) -> bool {
        ctx.world().resource::<Notebook>().flipping()
    }
    /// Which page the pointer is on (0 left, 1 right, -1 none) and where on it, in the pixels of its sheet (y down from the top).
    pub fn pointer_side(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<Notebook>().pointer_on_page().map_or(-1, |p| p.0)
    }
    /// The pointer on the page under it between the pixels of the sheet (what `pointer_x` and `pointer_y` cut to whole pixels): to draw with the hand.
    pub fn pointer_exact_x(ctx: &mut HostCtx) -> f64 {
        ctx.world().resource::<Notebook>().pointer_exact().map_or(-1.0, |p| f64::from(p.0))
    }
    pub fn pointer_exact_y(ctx: &mut HostCtx) -> f64 {
        ctx.world().resource::<Notebook>().pointer_exact().map_or(-1.0, |p| f64::from(p.1))
    }
    pub fn pointer_x(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<Notebook>().pointer_on_page().map_or(-1, |p| p.1)
    }
    pub fn pointer_y(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<Notebook>().pointer_on_page().map_or(-1, |p| p.2)
    }
    /// What the pointer is over: -1 nothing, 0 and up a tab, 100 the left page, 101 the right page.
    pub fn hover(ctx: &mut HostCtx) -> i64 {
        match ctx.world().resource::<Notebook>().hover() {
            Hit::Nothing => -1,
            Hit::Tab(i) => i as i64,
            Hit::Left => 100,
            Hit::Right => 101,
        }
    }
}

fn tick(time: Res<Time<Real>>, mut book: ResMut<Notebook>) {
    book.tick(time.delta_secs().min(0.1));
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.notebook: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(NotebookApi::module());
        app.init_resource::<Notebook>().add_systems(Update, tick);
    }
}

/// The text of `scripts/host.goboi`: the interface of `notebook` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.notebook (made by `cargo test` in crate/): the notebook module.\n{}", NotebookApi::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> Notebook {
        let mut b = Notebook::default();
        for (n, count) in [("jobs", 2), ("bestiary", 3), ("me", 1)] {
            let s = b.add_section(n, "#fff", "jobs");
            for i in 0..count {
                b.add_spread(s, &format!("{n}.{i}.l"), &format!("{n}.{i}.r"));
            }
        }
        b
    }

    fn settle(b: &mut Notebook) -> Vec<(usize, usize)> {
        let mut seen = vec![];
        for _ in 0..2000 {
            b.tick(0.016);
            if let Some(f) = b.flip()
                && seen.last() != Some(&f.to)
            {
                seen.push(f.to);
            }
        }
        seen
    }

    #[test]
    fn a_jump_turns_every_leaf_on_the_way() {
        let mut b = book();
        b.go(2, 0);
        assert_eq!(settle(&mut b), vec![(0, 1), (1, 0), (1, 1), (1, 2), (2, 0)]);
        assert_eq!(b.here(), (2, 0));
        assert!(!b.flipping());
    }

    #[test]
    fn far_jumps_turn_faster_than_a_single_leaf() {
        let mut b = book();
        b.go(2, 0);
        b.tick(0.0);
        let far = b.flip().unwrap().seconds;
        let mut c = book();
        c.turn(1);
        c.tick(0.0);
        assert!(far < c.flip().unwrap().seconds);
    }

    #[test]
    fn turning_stops_at_the_ends() {
        let mut b = book();
        b.turn(-1);
        assert!(!b.flipping());
        b.go(2, 0);
        settle(&mut b);
        b.turn(1);
        assert!(!b.flipping());
    }

    #[test]
    fn the_tab_lights_where_the_book_is_going() {
        let mut b = book();
        b.go_section(1);
        assert_eq!(b.section_now(), 1);
        assert_eq!(b.here(), (0, 0));
    }

    #[test]
    fn the_place_is_kept_when_the_pages_are_made_again() {
        let mut b = book();
        b.jump(1, 2);
        b.clear();
        b.add_section("jobs", "#fff", "jobs");
        b.add_section("bestiary", "#fff", "jobs");
        for i in 0..3 {
            b.add_spread(1, &format!("l{i}"), &format!("r{i}"));
        }
        b.add_spread(0, "l", "r");
        b.tick(0.0);
        assert_eq!(b.here(), (1, 2));
    }

    #[test]
    fn the_view_has_the_leaf_between_two_spreads() {
        let mut b = book();
        b.turn(1);
        b.tick(0.0);
        b.tick(0.2);
        match b.view() {
            View::Flip { left, right, front, back, angle } => {
                assert_eq!((left, right, front, back), ("jobs.0.l", "jobs.1.r", "jobs.0.r", "jobs.1.l"));
                assert!(angle > 0.0 && angle < std::f32::consts::PI);
            }
            View::Still { .. } => panic!("a leaf should be in the air"),
        }
    }

    #[test]
    fn a_point_finds_a_tab_or_a_page() {
        let half = cover_half();
        let (x0, y0, x1, y1) = tab_rect(2, true);
        assert_eq!(hit(Vec2::new((x0 + x1) / 2.0, (y0 + y1) / 2.0), 5), Hit::Tab(2));
        assert_eq!(hit(Vec2::new(40.0, 0.0), 5), Hit::Right);
        assert_eq!(hit(Vec2::new(-40.0, 0.0), 5), Hit::Left);
        assert_eq!(hit(Vec2::new(0.0, half.y + 50.0), 5), Hit::Nothing);
        // no tab, no hit on its place
        assert_eq!(hit(Vec2::new((x0 + x1) / 2.0, (y0 + y1) / 2.0), 2), Hit::Nothing);
    }
}
