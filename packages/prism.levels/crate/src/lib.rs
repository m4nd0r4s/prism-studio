//! `prism.levels`: the levels of a game and how far the player is. The Gobo host module `levels`:
//!
//! * `set_count(n)`, `ask(level, stars)`: how many there are, and gates;
//! * `finish(level, stars, points)`, `stars(level)`, `points(level)`, `is_open(level)`, `is_done(level)`, `next()`, `total()`, `reset()`;
//! * `open_page()`, `close_page()`, `is_page()`, `chosen()`, `set_title(title, back)`, `set_colours(back, ink, accent)`: the page to choose one.
use std::collections::BTreeMap;

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::ui::{ComputedNode, FocusPolicy};
#[allow(deprecated)] // what the UI documents' buttons carry until Bevy drops it
use bevy::ui::DeprecatedInteraction;
use bevy::window::PrimaryWindow;
use bevy_gobo::{GoboRuntime, GoboSave, HostCtx, SaveValue, ScriptSet};

/// The most stars a level gives.
const STARS: i64 = 3;
/// A cell of the page and the room between two, in logical pixels.
const CELL: f32 = 80.0;
const GAP: f32 = 12.0;
/// A finger that went further was pulling the page.
const SCROLLS: f32 = 10.0;

/// What the save has of a level.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Best {
    done: bool,
    stars: i64,
    points: i64,
}

/// Keeps the results. A trait, so that the rules can be tried without a game.
trait Book {
    fn of(&self, level: i64) -> Best;
    fn write(&mut self, level: i64, r: Option<Best>);
}

impl Book for GoboSave {
    fn of(&self, level: i64) -> Best {
        let stars = self.get_int(&format!("levels.{level}.stars"), -1);
        Best { done: stars >= 0, stars: stars.clamp(0, STARS), points: self.get_int(&format!("levels.{level}.points"), 0) }
    }
    fn write(&mut self, level: i64, r: Option<Best>) {
        let keys = [format!("levels.{level}.stars"), format!("levels.{level}.points")];
        match r {
            Some(r) => {
                self.set(&keys[0], SaveValue::Int(r.stars));
                self.set(&keys[1], SaveValue::Int(r.points));
            }
            None => keys.iter().for_each(|k| self.remove(k)),
        }
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq)]
enum Act {
    Level(i64),
    Back,
}

#[derive(Resource, Debug)]
pub struct Levels {
    count: i64,
    /// Stars of all levels together that open a level.
    gates: BTreeMap<i64, i64>,
    title: String,
    back: String,
    colours: [Color; 3],
    page: bool,
    chosen: Option<i64>,
    /// The level the keys are on; `count + 1` is "back".
    at: Option<i64>,
    columns: i64,
    scroll: f32,
    /// Where the keys begin: the level to play now.
    first: i64,
    /// The page goes to this level when it is known how large it is.
    show: Option<i64>,
    redraw: bool,
}

impl Default for Levels {
    fn default() -> Self {
        Self {
            count: 0,
            gates: BTreeMap::new(),
            title: "Levels".into(),
            back: "Back".into(),
            colours: [Color::srgb(0.07, 0.08, 0.12), Color::srgb(0.93, 0.95, 0.98), Color::srgb(1.0, 0.76, 0.3)],
            page: false,
            chosen: None,
            at: None,
            columns: 4,
            scroll: 0.0,
            first: 1,
            show: None,
            redraw: false,
        }
    }
}

impl Levels {
    fn there(&self, level: i64) -> Result<(), String> {
        if (1..=self.count).contains(&level) {
            return Ok(());
        }
        Err(match self.count {
            0 => "levels: say first how many there are: `levels::set_count(30)`".into(),
            n => format!("levels: they go from 1 to {n}, there is no {level}"),
        })
    }

    fn total(&self, book: &impl Book) -> i64 {
        (1..=self.count).map(|l| book.of(l).stars).sum()
    }

    /// The stars that are still missing at the gate of a level.
    fn missing(&self, level: i64, total: i64) -> i64 {
        (self.gates.get(&level).copied().unwrap_or(0) - total).max(0)
    }

    /// The first one, one that was played, and what comes after one that was; a gate asks for stars besides.
    fn is_open(&self, level: i64, book: &impl Book, total: i64) -> bool {
        book.of(level).done || ((level == 1 || book.of(level - 1).done) && self.missing(level, total) == 0)
    }

    /// Writes a result when it is better. True when something was.
    fn finish(&self, level: i64, stars: i64, points: i64, book: &mut impl Book) -> bool {
        let old = book.of(level);
        let new = Best { done: true, stars: stars.clamp(0, STARS).max(old.stars), points: if old.done { points.max(old.points) } else { points } };
        if new != old {
            book.write(level, Some(new));
        }
        new != old
    }

    /// What to play now: the first open one that was not done, else the first that lacks a star, else the last one.
    fn next(&self, book: &impl Book) -> i64 {
        let total = self.total(book);
        let first = |f: &dyn Fn(Best) -> bool| (1..=self.count).find(|l| f(book.of(*l)) && self.is_open(*l, book, total));
        first(&|b| !b.done).or_else(|| first(&|b| b.stars < STARS)).unwrap_or(self.count)
    }

    fn act(&mut self, act: Act, book: &impl Book) {
        match act {
            Act::Level(l) if self.is_open(l, book, self.total(book)) => {
                self.chosen = Some(l);
                self.page = false;
            }
            Act::Level(_) => {}
            Act::Back => self.page = false,
        }
    }

    /// The keys: to the side and a row up or down. Below the last row is "back".
    fn walk(&mut self, x: i64, y: i64) {
        let back = self.count + 1;
        let at = match self.at {
            None => self.first.clamp(1, back),
            Some(at) if at == back => {
                if y < 0 || x < 0 {
                    self.count
                } else {
                    back
                }
            }
            Some(at) => {
                let to = at + x + y * self.columns;
                let last_row = (at - 1) / self.columns == (self.count - 1) / self.columns;
                if to > self.count {
                    if y > 0 && !last_row { self.count } else { back }
                } else if to < 1 {
                    at
                } else {
                    to
                }
            }
        };
        self.at = Some(at);
        self.show = Some(at);
        self.redraw = true;
    }
}

#[derive(Component)]
struct Page;
#[derive(Component)]
struct List;

/// As many cells as fit beside each other.
fn columns(width: f32) -> i64 {
    (((width - 36.0 + GAP) / (CELL + GAP)).floor() as i64).clamp(3, 8)
}

#[allow(deprecated, clippy::too_many_arguments)]
fn play(
    mut levels: ResMut<Levels>,
    save: Option<Res<GoboSave>>,
    parts: Query<(&DeprecatedInteraction, &Act), Changed<DeprecatedInteraction>>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    pads: Query<&Gamepad>,
    touches: Option<Res<Touches>>,
    mut wheel: MessageReader<MouseWheel>,
    windows: Query<&Window, With<PrimaryWindow>>,
    list: Query<&ComputedNode, With<List>>,
    mut pressed: Local<Option<(Act, f32)>>,
) {
    let wheel: f32 = wheel.read().map(|w| if w.unit == MouseScrollUnit::Line { w.y * 40.0 } else { w.y }).sum();
    let Some(save) = save else { return };
    if !levels.page {
        *pressed = None;
        return;
    }
    let fit = windows.single().map_or(4, |w| columns(w.width()));
    if fit != levels.columns {
        (levels.columns, levels.redraw) = (fit, true);
    }
    let pulled: f32 = wheel + touches.map_or(0.0, |t| t.iter().map(|t| t.delta().y).sum());
    if let Ok(node) = list.single()
        && node.size().y > 0.0
    {
        let height = node.size().y * node.inverse_scale_factor();
        let rows = (levels.count + levels.columns - 1) / levels.columns;
        let most = (rows as f32 * (CELL + GAP) - GAP - height).max(0.0);
        let mut to = levels.scroll - pulled;
        if let Some(l) = levels.show.filter(|l| *l <= levels.count) {
            let top = ((l - 1) / levels.columns) as f32 * (CELL + GAP);
            to = to.clamp((top + CELL - height).min(top), top);
        }
        levels.show = None;
        let to = to.clamp(0.0, most);
        if to != levels.scroll {
            levels.scroll = to;
        }
    }
    // it counts when the finger goes up, so that the page can be pulled by its cells
    if let Some((_, far)) = pressed.as_mut() {
        *far += pulled.abs();
    }
    for (state, act) in &parts {
        match (*state, *pressed) {
            (DeprecatedInteraction::Pressed, _) => *pressed = Some((*act, 0.0)),
            (_, Some((was, far))) if was == *act => {
                *pressed = None;
                if far < SCROLLS {
                    levels.act(was, &*save);
                }
            }
            _ => {}
        }
    }
    let key = |k: KeyCode, b: GamepadButton| keys.as_ref().is_some_and(|i| i.just_pressed(k)) || pads.iter().any(|p| p.just_pressed(b));
    for (k, b, x, y) in [
        (KeyCode::ArrowLeft, GamepadButton::DPadLeft, -1, 0),
        (KeyCode::ArrowRight, GamepadButton::DPadRight, 1, 0),
        (KeyCode::ArrowUp, GamepadButton::DPadUp, 0, -1),
        (KeyCode::ArrowDown, GamepadButton::DPadDown, 0, 1),
    ] {
        if key(k, b) {
            levels.walk(x, y);
        }
    }
    if key(KeyCode::Escape, GamepadButton::East) {
        levels.act(Act::Back, &*save);
    }
    if key(KeyCode::Enter, GamepadButton::South)
        && let Some(at) = levels.at
    {
        let act = if at > levels.count { Act::Back } else { Act::Level(at) };
        levels.act(act, &*save);
    }
}

fn words(text: impl Into<String>, size: f32, ink: Color) -> impl Bundle {
    (Text::new(text), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(ink), FocusPolicy::Pass, Pickable::IGNORE)
}

/// The page is small: it is made again when something on it changes.
#[allow(deprecated)]
fn draw(mut commands: Commands, mut levels: ResMut<Levels>, save: Option<Res<GoboSave>>, page: Query<Entity, With<Page>>, mut list: Query<&mut ScrollPosition, With<List>>) {
    let Some(save) = save else { return };
    let there = !page.is_empty();
    if levels.page && there && !levels.redraw {
        if let Ok(mut s) = list.single_mut()
            && s.0.y != levels.scroll
        {
            s.0.y = levels.scroll;
        }
        return;
    }
    if !levels.page && !there {
        return;
    }
    for e in &page {
        commands.entity(e).despawn();
    }
    levels.redraw = false;
    if !levels.page {
        return;
    }
    let l = &*levels;
    let [back, ink, accent] = l.colours;
    let (soft, round) = (ink.with_alpha(0.12), |r: f32| BorderRadius::all(px(r)));
    let (total, next) = (l.total(&*save), l.next(&*save));
    let middle = Node { align_items: AlignItems::Center, justify_content: JustifyContent::Center, ..default() };
    commands
        .spawn((
            Page,
            Name::new("Levels"),
            // what is behind it gets no press
            DeprecatedInteraction::default(),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                row_gap: px(16),
                padding: UiRect::axes(px(18), px(22)),
                ..middle.clone()
            },
            BackgroundColor(back),
            GlobalZIndex(8_100),
        ))
        .with_children(|p| {
            p.spawn(words(&l.title, 34.0, ink));
            p.spawn(words(format!("{total} / {}", l.count * STARS), 18.0, accent));
            p.spawn((
                List,
                Node {
                    width: px(l.columns as f32 * (CELL + GAP) - GAP),
                    flex_wrap: FlexWrap::Wrap,
                    align_content: AlignContent::Start,
                    flex_shrink: 1.0,
                    min_height: px(0),
                    column_gap: px(GAP),
                    row_gap: px(GAP),
                    overflow: Overflow::scroll_y(),
                    ..default()
                },
                ScrollPosition(Vec2::new(0.0, l.scroll)),
            ))
            .with_children(|p| {
                for level in 1..=l.count {
                    let (r, open) = (save.of(level), l.is_open(level, &*save, total));
                    let edge = if l.at == Some(level) {
                        ink
                    } else if level == next && open && !r.done {
                        accent
                    } else {
                        Color::NONE
                    };
                    let node = Node {
                        width: px(CELL),
                        height: px(CELL),
                        flex_shrink: 0.0,
                        flex_direction: FlexDirection::Column,
                        row_gap: px(8),
                        border: px(3).all(),
                        border_radius: round(16.0),
                        ..middle.clone()
                    };
                    let fill = if open { soft } else { soft.with_alpha(0.04) };
                    p.spawn((Act::Level(level), DeprecatedInteraction::default(), node, BackgroundColor(fill), BorderColor::all(edge))).with_children(|p| {
                        p.spawn(words(level.to_string(), 26.0, if open { ink } else { ink.with_alpha(0.3) }));
                        let missing = l.missing(level, total);
                        if !open && missing > 0 {
                            p.spawn(words(format!("{total} / {}", total + missing), 15.0, accent));
                            return;
                        }
                        p.spawn((Node { column_gap: px(5), ..default() }, Pickable::IGNORE)).with_children(|p| {
                            for s in 1..=STARS {
                                let on = open && s <= r.stars;
                                let dot = Node { width: px(11), height: px(11), border_radius: round(2.5), ..default() };
                                // a square on its corner: a star for every font
                                let turned = UiTransform { rotation: Rot2::degrees(45.0), ..default() };
                                let colour = if on { accent } else { ink.with_alpha(if open { 0.2 } else { 0.07 }) };
                                p.spawn((dot, turned, BackgroundColor(colour), Pickable::IGNORE));
                            }
                        });
                    });
                }
            });
            let node = Node { min_width: px(200), min_height: px(50), flex_shrink: 0.0, border_radius: round(25.0), ..middle.clone() };
            let lit = if l.at.is_some_and(|a| a > l.count) { accent.with_alpha(0.5) } else { soft };
            p.spawn((Act::Back, DeprecatedInteraction::default(), node, BackgroundColor(lit))).with_child(words(&l.back, 21.0, ink));
        });
}

pub struct Api;

fn with<R>(ctx: &mut HostCtx, f: impl FnOnce(&mut Levels, &mut GoboSave) -> R) -> R {
    ctx.world().resource_scope(|world, mut save: Mut<GoboSave>| f(&mut world.resource_mut::<Levels>(), &mut save))
}

#[gobo::module(name = "levels", ctx = HostCtx)]
impl Api {
    /// How many levels there are. They are counted from 1.
    pub fn set_count(ctx: &mut HostCtx, n: i64) {
        with(ctx, |l, _| (l.count, l.redraw) = (n.clamp(0, 2000), true));
    }
    pub fn count(ctx: &mut HostCtx) -> i64 {
        with(ctx, |l, _| l.count)
    }
    /// A gate: this level opens only with so many stars of all levels together.
    pub fn ask(ctx: &mut HostCtx, level: i64, stars: i64) -> Result<(), String> {
        with(ctx, |l, _| {
            l.there(level)?;
            l.gates.insert(level, stars.max(0));
            l.redraw = true;
            Ok(())
        })
    }
    /// The player came through a level, with 0 to 3 stars and some points. The best of each is kept, and the next one opens. True when it was better than before.
    pub fn finish(ctx: &mut HostCtx, level: i64, stars: i64, points: i64) -> Result<bool, String> {
        with(ctx, |l, save| l.there(level).map(|()| l.finish(level, stars, points, save)))
    }
    /// The best stars of a level, 0 to 3.
    pub fn stars(ctx: &mut HostCtx, level: i64) -> Result<i64, String> {
        with(ctx, |l, save| l.there(level).map(|()| save.of(level).stars))
    }
    /// The most points of a level.
    pub fn points(ctx: &mut HostCtx, level: i64) -> Result<i64, String> {
        with(ctx, |l, save| l.there(level).map(|()| save.of(level).points))
    }
    /// May it be played?
    pub fn is_open(ctx: &mut HostCtx, level: i64) -> Result<bool, String> {
        with(ctx, |l, save| l.there(level).map(|()| l.is_open(level, save, l.total(save))))
    }
    /// Did the player come through it?
    pub fn is_done(ctx: &mut HostCtx, level: i64) -> Result<bool, String> {
        with(ctx, |l, save| l.there(level).map(|()| save.of(level).done))
    }
    /// The level to play now: the first open one that was not done, or else the first that lacks a star. 0 without levels.
    pub fn next(ctx: &mut HostCtx) -> i64 {
        with(ctx, |l, save| l.next(save))
    }
    /// The stars of all levels together.
    pub fn total(ctx: &mut HostCtx) -> i64 {
        with(ctx, |l, save| l.total(save))
    }
    /// Forgets every result.
    pub fn reset(ctx: &mut HostCtx) {
        with(ctx, |l, save| {
            (1..=l.count).for_each(|i| save.write(i, None));
            l.redraw = true;
        });
    }
    /// Shows the page with all levels, at the one to play now.
    pub fn open_page(ctx: &mut HostCtx) {
        with(ctx, |l, save| {
            let next = l.next(save);
            (l.page, l.at, l.first, l.show, l.redraw) = (true, None, next, Some(next), true);
        });
    }
    pub fn close_page(ctx: &mut HostCtx) {
        with(ctx, |l, _| l.page = false);
    }
    pub fn is_page(ctx: &mut HostCtx) -> bool {
        with(ctx, |l, _| l.page)
    }
    /// The level the player picked on the page, said once; 0 when there is none. The page is closed by then.
    pub fn chosen(ctx: &mut HostCtx) -> i64 {
        with(ctx, |l, _| l.chosen.take().unwrap_or(0))
    }
    /// The words over the page, and on the button that closes it.
    pub fn set_title(ctx: &mut HostCtx, title: String, back: String) {
        with(ctx, |l, _| (l.title, l.back, l.redraw) = (title, back, true));
    }
    /// The colours of the page, as `"#101820"`: what is behind, the numbers, and the stars.
    pub fn set_colours(ctx: &mut HostCtx, back: String, ink: String, stars: String) -> Result<(), String> {
        let mut all = [Color::NONE; 3];
        for (to, text) in all.iter_mut().zip([back, ink, stars]) {
            *to = Srgba::hex(&text).map_err(|e| format!("levels::set_colours: `{text}`: {e}"))?.into();
        }
        with(ctx, |l, _| (l.colours, l.redraw) = (all, true));
        Ok(())
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.levels: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        systems(app);
    }
}

fn systems(app: &mut App) {
    app.init_resource::<Levels>().add_message::<MouseWheel>();
    app.add_systems(Update, play.before(ScriptSet::Update)).add_systems(Update, draw.after(ScriptSet::Update));
}

/// The text of `scripts/host.goboi`: the interface of `levels` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.levels (made by `cargo test` in crate/): the levels module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Paper(BTreeMap<i64, Best>);
    impl Book for Paper {
        fn of(&self, level: i64) -> Best {
            self.0.get(&level).copied().unwrap_or_default()
        }
        fn write(&mut self, level: i64, r: Option<Best>) {
            match r {
                Some(r) => self.0.insert(level, r),
                None => self.0.remove(&level),
            };
        }
    }

    fn levels(count: i64) -> Levels {
        Levels { count, ..default() }
    }

    fn open(l: &Levels, p: &Paper) -> Vec<i64> {
        (1..=l.count).filter(|i| l.is_open(*i, p, l.total(p))).collect()
    }

    #[test]
    fn one_opens_the_next_and_the_best_is_kept() {
        let (l, mut p) = (levels(5), Paper::default());
        assert_eq!((open(&l, &p), l.next(&p)), (vec![1], 1));
        assert!(l.finish(1, 2, 300, &mut p));
        assert!(!l.finish(1, 1, 200, &mut p), "worse in both");
        assert!(l.finish(1, 0, 400, &mut p));
        assert_eq!(p.of(1), Best { done: true, stars: 2, points: 400 });
        assert!(l.finish(2, 0, -5, &mut p), "without a star it is still done");
        assert_eq!((open(&l, &p), l.next(&p), p.of(2).points), (vec![1, 2, 3], 3, -5));
        for i in 3..=5 {
            l.finish(i, 9, 0, &mut p);
        }
        assert_eq!((l.total(&p), l.next(&p)), (2 + 9, 1), "three is the most; all are done, and the first lacks a star");
        for i in 1..=2 {
            l.finish(i, 3, 0, &mut p);
        }
        assert_eq!(l.next(&p), 5, "nothing is left");
        assert!(l.there(0).is_err() && l.there(6).is_err() && levels(0).there(1).unwrap_err().contains("set_count"));
    }

    #[test]
    fn a_gate_asks_for_stars() {
        let (mut l, mut p) = (levels(4), Paper::default());
        l.gates.insert(3, 5);
        l.finish(1, 1, 0, &mut p);
        l.finish(2, 3, 0, &mut p);
        assert_eq!((open(&l, &p), l.missing(3, l.total(&p)), l.next(&p)), (vec![1, 2], 1, 1), "the star that is missing is to be had in the first");
        l.act(Act::Level(3), &p);
        assert_eq!(l.chosen, None);
        l.finish(1, 2, 0, &mut p);
        assert_eq!((open(&l, &p), l.next(&p)), (vec![1, 2, 3], 3));
        l.page = true;
        l.act(Act::Level(3), &p);
        assert_eq!((l.chosen, l.page), (Some(3), false));
    }

    #[test]
    fn the_keys_go_through_the_rows_to_the_button() {
        let mut l = levels(10);
        l.first = 3;
        let mut go = |x, y| {
            l.walk(x, y);
            l.at.unwrap()
        };
        // 1 2 3 4 / 5 6 7 8 / 9 10 / back
        assert_eq!([go(1, 0), go(0, 1), go(0, 1), go(0, 1), go(0, 1)], [3, 7, 10, 11, 11]);
        assert_eq!([go(0, -1), go(0, -1), go(0, -1), go(0, -1), go(-1, 0), go(-1, 0)], [10, 6, 2, 2, 1, 1]);
        assert_eq!((columns(320.0), columns(405.0), columns(1920.0)), (3, 4, 8));
    }

    #[test]
    fn the_page_comes_and_goes() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy_gobo::GoboPlugin));
        systems(&mut app);
        let pages = |app: &mut App| app.world_mut().query_filtered::<(), With<Page>>().iter(app.world()).count();
        app.world_mut().resource_mut::<Levels>().count = 12;
        app.update();
        assert_eq!(pages(&mut app), 0);
        app.world_mut().resource_mut::<Levels>().page = true;
        app.update();
        app.update();
        assert_eq!((pages(&mut app), app.world_mut().query::<&Act>().iter(app.world()).count()), (1, 13));
        app.world_mut().resource_mut::<Levels>().page = false;
        app.update();
        assert_eq!(pages(&mut app), 0);
    }
}
