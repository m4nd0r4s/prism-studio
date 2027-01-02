//! `prism.options`: the settings page of a game. The Gobo host module `options`: rows (`slider`, `toggle`, `choice`,
//! `button`), the page (`open`, `close`, `is_open`) and what the player chose (`changed`, `value`, `is_on`, `chosen`).
//! The volumes and the full screen apply by themselves, and everything is a preference of the player.
use std::collections::VecDeque;

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
#[allow(deprecated)] // what a press is until Bevy drops it
use bevy::ui::DeprecatedInteraction;
use bevy::window::{MonitorSelection, PrimaryWindow, WindowMode};
use bevy_gobo::{Bus, GoboAudio, GoboRuntime, GoboSave, HostCtx, SaveValue, ScriptSet};

/// The height of a row: a finger is wider than a mouse.
const ROW: f32 = 58.0;
/// A finger that went so far scrolls, and presses nothing.
const SCROLLS: f32 = 10.0;

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Slider,
    Toggle,
    Choice(Vec<String>),
    Button,
}

#[derive(Clone, Debug, PartialEq)]
struct Row {
    id: String,
    label: String,
    kind: Kind,
    /// 0 to 1, 0 or 1, or the number of the name.
    value: f64,
}

impl Row {
    fn tidy(&self, v: f64) -> f64 {
        let v = if v.is_finite() { v } else { 0.0 };
        match &self.kind {
            Kind::Slider => (v.clamp(0.0, 1.0) * 1000.0).round() / 1000.0,
            Kind::Toggle => f64::from(u8::from(v >= 0.5)),
            Kind::Choice(names) => v.round().clamp(0.0, names.len().saturating_sub(1) as f64),
            Kind::Button => 0.0,
        }
    }

    /// One step to the left or to the right.
    fn step(&self, by: f64) -> f64 {
        match &self.kind {
            // on the tenths, wherever a script put it
            Kind::Slider => self.tidy((self.value * 10.0 + by).round() / 10.0),
            Kind::Toggle => f64::from(u8::from(by > 0.0)),
            Kind::Choice(names) => (self.value + by).rem_euclid(names.len().max(1) as f64),
            Kind::Button => 0.0,
        }
    }

    /// What Enter or a tap on the row does.
    fn press(&self) -> f64 {
        match self.kind {
            Kind::Toggle => 1.0 - self.value,
            Kind::Choice(_) => self.step(1.0),
            _ => self.value,
        }
    }

    fn bus(&self) -> Option<Bus> {
        if self.kind != Kind::Slider {
            return None;
        }
        Some(match self.id.as_str() {
            "volume" => Bus::Master,
            "sfx" => Bus::Sfx,
            "music" => Bus::Music,
            "ambience" => Bus::Ambience,
            "voices" => Bus::Voices,
            "interface" => Bus::Interface,
            _ => return None,
        })
    }

    fn is_full(&self) -> bool {
        self.id == "full" && self.kind == Kind::Toggle
    }

    fn key(&self) -> String {
        format!("prefs.options.{}", self.id)
    }
}

/// What a part of the page does when it is pressed.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
enum Act {
    Step(usize, f64),
    Press(usize),
    Back,
}

#[derive(Resource, Debug)]
pub struct Options {
    rows: Vec<Row>,
    title: String,
    back: String,
    colours: [Color; 3],
    open: bool,
    /// The row the keys are on (the last is "back"); nothing until a key is used.
    at: Option<usize>,
    scroll: f32,
    changed: VecDeque<String>,
    /// Rows whose value has to be applied and remembered.
    apply: Vec<String>,
    redraw: bool,
    /// It was this package that stopped the clock.
    stopped: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            title: "Settings".into(),
            back: "Back".into(),
            colours: [Color::srgb(0.07, 0.08, 0.12), Color::srgb(0.93, 0.95, 0.98), Color::srgb(0.33, 0.6, 0.95)],
            open: false,
            at: None,
            scroll: 0.0,
            changed: VecDeque::new(),
            apply: Vec::new(),
            redraw: false,
            stopped: false,
        }
    }
}

impl Options {
    fn find(&self, id: &str) -> Result<&Row, String> {
        self.rows.iter().find(|r| r.id == id).ok_or_else(|| format!("options: there is no row `{id}`"))
    }

    /// Adds a row, or puts a new one in the place of the same id (another language, a longer list). `had`: what the player chose.
    fn add(&mut self, mut row: Row, had: Option<f64>) {
        row.value = row.tidy(had.unwrap_or(row.value));
        self.apply.push(row.id.clone());
        match self.rows.iter_mut().find(|r| r.id == row.id) {
            Some(old) => *old = row,
            None => self.rows.push(row),
        }
        self.redraw = true;
    }

    fn set(&mut self, i: usize, v: f64, by_player: bool) {
        let Some(row) = self.rows.get_mut(i) else { return };
        let v = row.tidy(v);
        if row.value != v || row.kind == Kind::Button {
            row.value = v;
            self.redraw = true;
            self.apply.push(row.id.clone());
            if by_player {
                self.changed.push_back(row.id.clone());
            }
        }
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Step(i, by) => {
                if let Some(v) = self.rows.get(i).map(|r| r.step(by)) {
                    self.set(i, v, true);
                }
            }
            Act::Press(i) => {
                if let Some(v) = self.rows.get(i).map(Row::press) {
                    self.set(i, v, true);
                }
            }
            Act::Back => self.open = false,
        }
    }

    /// The next row up or down that is on the page; the last is "back".
    fn walk(&mut self, by: isize) {
        let n = self.rows.len() as isize + 1;
        let mut at = self.at.map_or(if by > 0 { -1 } else { n }, |a| a as isize);
        loop {
            at = (at + by).rem_euclid(n);
            if self.rows.get(at as usize).is_none_or(shown) {
                break;
            }
        }
        self.at = Some(at as usize);
        self.redraw = true;
    }
}

/// A phone has no window.
fn shown(row: &Row) -> bool {
    !(row.is_full() && cfg!(any(target_os = "android", target_os = "ios")))
}

/// Applies and remembers what changed.
fn apply(mut options: ResMut<Options>, save: Option<ResMut<GoboSave>>, audio: Option<ResMut<GoboAudio>>, mut window: Query<&mut Window, With<PrimaryWindow>>) {
    if options.apply.is_empty() {
        return;
    }
    let (mut save, mut audio) = (save, audio);
    for id in std::mem::take(&mut options.apply) {
        let Ok(row) = options.find(&id) else { continue };
        if row.kind == Kind::Button {
            continue;
        }
        if let Some(save) = &mut save
            && save.get(&row.key()).is_none_or(|_| save.get_float(&row.key(), -1.0) != row.value)
        {
            save.set(&row.key(), SaveValue::Float(row.value));
        }
        if let (Some(bus), Some(audio)) = (row.bus(), &mut audio) {
            audio.set_volume(bus, row.value as f32);
        }
        if row.is_full()
            && shown(row)
            && let Ok(mut w) = window.single_mut()
        {
            let want = if row.value > 0.5 { WindowMode::BorderlessFullscreen(MonitorSelection::Current) } else { WindowMode::Windowed };
            // one that is windowed already is left alone
            if (w.mode == WindowMode::Windowed) != (want == WindowMode::Windowed) {
                w.mode = want;
            }
        }
    }
}

#[derive(Component)]
struct Page;
#[derive(Component)]
struct List;

#[allow(deprecated, clippy::too_many_arguments)]
fn play(
    mut options: ResMut<Options>,
    mut game: ResMut<Time<Virtual>>,
    parts: Query<(&DeprecatedInteraction, &Act), Changed<DeprecatedInteraction>>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    pads: Query<&Gamepad>,
    touches: Option<Res<Touches>>,
    mut wheel: MessageReader<MouseWheel>,
    list: Query<(&ComputedNode, &Children), With<List>>,
    sizes: Query<&ComputedNode>,
    mut pressed: Local<Option<(Act, f32)>>,
) {
    let wheel: f32 = wheel.read().map(|w| if w.unit == MouseScrollUnit::Line { w.y * 40.0 } else { w.y }).sum();
    if options.open != options.stopped {
        // a game that stands still already is left to whoever stopped it
        if options.open && !game.is_paused() {
            game.pause();
            options.stopped = true;
        } else if !options.open {
            game.unpause();
            options.stopped = false;
        }
    }
    if !options.open {
        *pressed = None;
        return;
    }
    // a page that is taller than the screen
    let pulled: f32 = wheel + touches.map_or(0.0, |t| t.iter().map(|t| t.delta().y).sum());
    if pulled != 0.0
        && let Ok((node, kids)) = list.single()
    {
        let scale = node.inverse_scale_factor();
        let whole: f32 = kids.iter().filter_map(|k| sizes.get(k).ok()).map(|n| n.size().y * scale).sum();
        let most = (whole - node.size().y * scale).max(0.0);
        options.scroll = (options.scroll - pulled).clamp(0.0, most);
    }
    // it counts when the finger goes up, so that a page can be pulled by its buttons
    if let Some((_, far)) = pressed.as_mut() {
        *far += pulled.abs();
    }
    for (state, act) in &parts {
        match (*state, *pressed) {
            (DeprecatedInteraction::Pressed, _) => *pressed = Some((*act, 0.0)),
            (_, Some((was, far))) if was == *act => {
                *pressed = None;
                if far < SCROLLS {
                    options.at = None;
                    options.act(was);
                }
            }
            _ => {}
        }
    }
    let key = |k: KeyCode, b: GamepadButton| keys.as_ref().is_some_and(|i| i.just_pressed(k)) || pads.iter().any(|p| p.just_pressed(b));
    if key(KeyCode::Escape, GamepadButton::East) {
        options.act(Act::Back);
    }
    if key(KeyCode::ArrowDown, GamepadButton::DPadDown) {
        options.walk(1);
    }
    if key(KeyCode::ArrowUp, GamepadButton::DPadUp) {
        options.walk(-1);
    }
    let Some(at) = options.at else { return };
    if key(KeyCode::ArrowRight, GamepadButton::DPadRight) {
        options.act(Act::Step(at, 1.0));
    }
    if key(KeyCode::ArrowLeft, GamepadButton::DPadLeft) {
        options.act(Act::Step(at, -1.0));
    }
    if key(KeyCode::Enter, GamepadButton::South) {
        let act = if at == options.rows.len() { Act::Back } else { Act::Press(at) };
        options.act(act);
    }
}

fn words(text: &str, size: f32, ink: Color) -> impl Bundle {
    (Text::new(text), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(ink), Pickable::IGNORE)
}

/// A part that can be pressed.
#[allow(deprecated)]
fn part(act: Act, node: Node, back: Color) -> impl Bundle {
    (act, DeprecatedInteraction::default(), Node { align_items: AlignItems::Center, justify_content: JustifyContent::Center, ..node }, BackgroundColor(back))
}

/// The page is small: it is made again when something on it changes.
#[allow(deprecated)]
fn draw(mut commands: Commands, mut options: ResMut<Options>, page: Query<Entity, With<Page>>, mut list: Query<&mut ScrollPosition, With<List>>) {
    let there = !page.is_empty();
    if options.open && there && !options.redraw {
        if let Ok(mut s) = list.single_mut()
            && s.0.y != options.scroll
        {
            s.0.y = options.scroll;
        }
        return;
    }
    if !options.open && !there {
        return;
    }
    for e in &page {
        commands.entity(e).despawn();
    }
    options.redraw = false;
    if !options.open {
        return;
    }
    let o = &*options;
    let [back, ink, accent] = o.colours;
    let soft = ink.with_alpha(0.1);
    let round = |r: f32| BorderRadius::all(px(r));
    let square = || Node { width: px(46), height: px(42), flex_shrink: 0.0, border_radius: round(10.0), ..default() };
    commands
        .spawn((
            Page,
            Name::new("Options"),
            // what is behind it gets no press
            DeprecatedInteraction::default(),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: px(14),
                padding: UiRect::axes(px(18), px(22)),
                ..default()
            },
            BackgroundColor(back),
            GlobalZIndex(8_200),
        ))
        .with_children(|p| {
            p.spawn(words(&o.title, 34.0, ink));
            p.spawn((
                List,
                Node {
                    width: percent(100),
                    max_width: px(640),
                    flex_direction: FlexDirection::Column,
                    flex_shrink: 1.0,
                    min_height: px(0),
                    overflow: Overflow::scroll_y(),
                    ..default()
                },
                ScrollPosition(Vec2::new(0.0, o.scroll)),
            ))
            .with_children(|p| {
                for (i, row) in o.rows.iter().enumerate().filter(|(_, r)| shown(r)) {
                    let lit = if o.at == Some(i) { soft } else { Color::NONE };
                    let node = Node {
                        width: percent(100),
                        min_height: px(ROW),
                        flex_shrink: 0.0,
                        padding: UiRect::axes(px(14), px(6)),
                        column_gap: px(10),
                        border_radius: round(12.0),
                        ..default()
                    };
                    p.spawn(part(Act::Press(i), node, lit)).with_children(|p| {
                        p.spawn((words(&row.label, 21.0, if row.kind == Kind::Button { accent } else { ink }), Node { flex_grow: 1.0, ..default() }));
                        match &row.kind {
                            Kind::Slider => {
                                p.spawn(part(Act::Step(i, -1.0), square(), soft)).with_child(words("-", 24.0, ink));
                                p.spawn((
                                    Node { width: px(110), height: px(10), border_radius: round(5.0), overflow: Overflow::clip(), ..default() },
                                    BackgroundColor(soft),
                                    Pickable::IGNORE,
                                ))
                                .with_child((Node { width: percent(row.value as f32 * 100.0), height: percent(100), ..default() }, BackgroundColor(accent), Pickable::IGNORE));
                                p.spawn(part(Act::Step(i, 1.0), square(), soft)).with_child(words("+", 24.0, ink));
                            }
                            Kind::Toggle => {
                                let on = row.value > 0.5;
                                p.spawn((
                                    Node {
                                        width: px(62),
                                        height: px(34),
                                        padding: px(4).all(),
                                        flex_shrink: 0.0,
                                        justify_content: if on { JustifyContent::End } else { JustifyContent::Start },
                                        border_radius: round(17.0),
                                        ..default()
                                    },
                                    BackgroundColor(if on { accent } else { soft }),
                                    Pickable::IGNORE,
                                ))
                                .with_child((Node { width: px(26), height: px(26), border_radius: round(13.0), ..default() }, BackgroundColor(ink), Pickable::IGNORE));
                            }
                            Kind::Choice(names) => {
                                p.spawn(part(Act::Step(i, -1.0), square(), soft)).with_child(words("<", 21.0, ink));
                                let name = names.get(row.value as usize).map_or("", String::as_str);
                                p.spawn(Node { min_width: px(110), justify_content: JustifyContent::Center, ..default() }).with_child(words(name, 19.0, accent));
                                p.spawn(part(Act::Step(i, 1.0), square(), soft)).with_child(words(">", 21.0, ink));
                            }
                            Kind::Button => {}
                        }
                    });
                }
            });
            let lit = if o.at == Some(o.rows.len()) { accent } else { soft };
            p.spawn(part(Act::Back, Node { min_width: px(200), min_height: px(50), flex_shrink: 0.0, border_radius: round(25.0), ..default() }, lit)).with_child(words(&o.back, 21.0, ink));
        });
}

pub struct Api;

fn options<'a>(ctx: &'a mut HostCtx) -> Mut<'a, Options> {
    ctx.world().resource_mut::<Options>()
}

fn add(ctx: &mut HostCtx, id: String, label: String, kind: Kind, value: f64) -> Result<(), String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(format!("options: an id has letters, digits and `_`, not `{id}`"));
    }
    let row = Row { id, label, kind, value };
    // (the same menu is entered again and again)
    if options(ctx).rows.iter().any(|r| Row { value: row.value, ..r.clone() } == row) {
        return Ok(());
    }
    let had = ctx.world().get_resource::<GoboSave>().filter(|s| s.get(&row.key()).is_some()).map(|s| s.get_float(&row.key(), value));
    options(ctx).add(row, had);
    Ok(())
}

#[gobo::module(name = "options", ctx = HostCtx)]
impl Api {
    /// A row with a bar from 0 to 1. `volume`, `sfx`, `music`, `ambience`, `voices` and `interface` are the volumes of these buses and apply by themselves.
    pub fn slider(ctx: &mut HostCtx, id: String, label: String, start: f64) -> Result<(), String> {
        add(ctx, id, label, Kind::Slider, start)
    }
    /// A row with a switch. `full` is the full screen, and applies by itself.
    pub fn toggle(ctx: &mut HostCtx, id: String, label: String, start: bool) -> Result<(), String> {
        add(ctx, id, label, Kind::Toggle, f64::from(u8::from(start)))
    }
    /// A row with one of a few names; `start` is its number, from 0.
    pub fn choice(ctx: &mut HostCtx, id: String, label: String, names: Vec<String>, start: i64) -> Result<(), String> {
        if names.is_empty() {
            return Err(format!("options::choice: `{id}` has no names"));
        }
        add(ctx, id, label, Kind::Choice(names), start as f64)
    }
    /// A row that is pressed: `changed` says its id.
    pub fn button(ctx: &mut HostCtx, id: String, label: String) -> Result<(), String> {
        add(ctx, id, label, Kind::Button, 0.0)
    }
    /// The words over the page, and on the button that closes it.
    pub fn set_title(ctx: &mut HostCtx, title: String, back: String) {
        let mut o = options(ctx);
        (o.title, o.back, o.redraw) = (title, back, true);
    }
    /// The colours of the page, as `"#101820"`: what is behind, the letters, and what is on.
    pub fn set_colours(ctx: &mut HostCtx, back: String, ink: String, accent: String) -> Result<(), String> {
        let mut all = [Color::NONE; 3];
        for (to, text) in all.iter_mut().zip([back, ink, accent]) {
            *to = Srgba::hex(&text).map_err(|e| format!("options::set_colours: `{text}`: {e}"))?.into();
        }
        let mut o = options(ctx);
        (o.colours, o.redraw) = (all, true);
        Ok(())
    }
    /// Takes a row away.
    pub fn remove(ctx: &mut HostCtx, id: String) {
        let mut o = options(ctx);
        o.rows.retain(|r| r.id != id);
        (o.at, o.redraw) = (None, true);
    }
    /// Shows the page over the game, which stands still until it is closed.
    pub fn open(ctx: &mut HostCtx) {
        let mut o = options(ctx);
        (o.open, o.at, o.scroll, o.redraw) = (true, None, 0.0, true);
    }
    pub fn close(ctx: &mut HostCtx) {
        options(ctx).open = false;
    }
    pub fn is_open(ctx: &mut HostCtx) -> bool {
        options(ctx).open
    }
    /// The id of a row the player changed or pressed, each time once; `""` when there is none.
    pub fn changed(ctx: &mut HostCtx) -> String {
        options(ctx).changed.pop_front().unwrap_or_default()
    }
    /// What a slider says, from 0 to 1.
    pub fn value(ctx: &mut HostCtx, id: String) -> Result<f64, String> {
        Ok(options(ctx).find(&id)?.value)
    }
    /// Is a switch on?
    pub fn is_on(ctx: &mut HostCtx, id: String) -> Result<bool, String> {
        Ok(options(ctx).find(&id)?.value > 0.5)
    }
    /// The number of the chosen name, from 0.
    pub fn chosen(ctx: &mut HostCtx, id: String) -> Result<i64, String> {
        Ok(options(ctx).find(&id)?.value as i64)
    }
    /// Sets a row from a script: 0 to 1, 0 or 1, or the number of a name. `changed` does not tell it.
    pub fn set_value(ctx: &mut HostCtx, id: String, value: f64) -> Result<(), String> {
        let mut o = options(ctx);
        o.find(&id)?;
        let i = o.rows.iter().position(|r| r.id == id).unwrap_or_default();
        o.set(i, value, false);
        Ok(())
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.options: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        systems(app);
    }
}

fn systems(app: &mut App) {
    app.init_resource::<Options>().add_message::<MouseWheel>();
    app.add_systems(Update, play.before(ScriptSet::Update)).add_systems(Update, (apply, draw).chain().after(ScriptSet::Update));
}

/// The text of `scripts/host.goboi`: the interface of `options` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.options (made by `cargo test` in crate/): the options module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, kind: Kind, value: f64) -> Row {
        Row { id: id.into(), label: id.into(), kind, value }
    }

    fn page() -> Options {
        let mut o = Options::default();
        o.add(row("music", Kind::Slider, 0.6), None);
        o.add(row("buzz", Kind::Toggle, 1.0), None);
        o.add(row("level", Kind::Choice(vec!["Calm".into(), "Normal".into(), "Hard".into()]), 1.0), None);
        o.add(row("erase", Kind::Button, 0.0), None);
        o
    }

    #[test]
    fn rows_step_and_say_so_once() {
        let mut o = page();
        for _ in 0..6 {
            o.act(Act::Step(0, 1.0));
        }
        assert_eq!((o.rows[0].value, o.changed.len()), (1.0, 4), "at the end it does not change");
        o.changed.clear();
        o.act(Act::Press(1));
        o.act(Act::Step(1, -1.0));
        o.act(Act::Step(2, 1.0));
        o.act(Act::Step(2, 1.0));
        o.act(Act::Press(3));
        o.act(Act::Press(3));
        assert_eq!((o.rows[1].value, o.rows[2].value), (0.0, 0.0), "the names go round");
        assert_eq!(o.changed, ["buzz", "level", "level", "erase", "erase"]);
        o.changed.clear();
        o.set(0, 0.33, false);
        o.act(Act::Step(0, 1.0));
        assert_eq!((o.rows[0].value, o.changed.len()), (0.4, 1), "back on the tenths, and a script is no news");
    }

    #[test]
    fn what_the_player_chose_comes_before_the_start() {
        let mut o = page();
        o.add(row("music", Kind::Slider, 0.6), Some(0.2));
        o.add(row("level", Kind::Choice(vec!["Calm".into(), "Normal".into()]), 0.0), Some(2.0));
        assert_eq!(o.rows.iter().map(|r| r.value).collect::<Vec<_>>(), [0.2, 1.0, 1.0, 0.0], "a list that got shorter");
        assert!(o.find("nope").is_err());
    }

    #[test]
    fn the_volumes_are_buses() {
        assert!(row("volume", Kind::Slider, 0.0).bus().is_some() && row("volume", Kind::Toggle, 0.0).bus().is_none());
        assert!(row("speed", Kind::Slider, 0.0).bus().is_none());
    }

    #[test]
    fn the_keys_walk_over_the_page_and_the_game_stands_still() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).init_resource::<ButtonInput<KeyCode>>();
        systems(&mut app);
        *app.world_mut().resource_mut::<Options>() = page();
        app.update();
        let parts = |app: &mut App| app.world_mut().query::<&Act>().iter(app.world()).count();
        assert_eq!(parts(&mut app), 0);
        app.world_mut().resource_mut::<Options>().open = true;
        app.update();
        app.update();
        assert!(app.world().resource::<Time<Virtual>>().is_paused());
        assert_eq!(parts(&mut app), 4 + 2 + 2 + 1);
        let mut key = |k: KeyCode| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.clear();
            keys.press(k);
            app.update();
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(k);
            keys.clear();
            let o = app.world().resource::<Options>();
            (o.at, o.rows[0].value, o.open)
        };
        assert_eq!(key(KeyCode::ArrowRight), (None, 0.6, true), "the keys are nowhere yet");
        assert_eq!(key(KeyCode::ArrowDown), (Some(0), 0.6, true));
        assert_eq!(key(KeyCode::ArrowLeft), (Some(0), 0.5, true));
        assert_eq!(key(KeyCode::ArrowUp), (Some(4), 0.5, true), "round to `back`");
        assert_eq!(key(KeyCode::Enter), (Some(4), 0.5, false));
        app.update();
        assert!(!app.world().resource::<Time<Virtual>>().is_paused());
        assert_eq!(parts(&mut app), 0);
    }

    #[test]
    fn a_button_counts_when_the_finger_goes_up() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        systems(&mut app);
        *app.world_mut().resource_mut::<Options>() = Options { open: true, ..page() };
        app.update();
        let plus = app.world_mut().query::<(Entity, &Act)>().iter(app.world()).find(|(_, a)| **a == Act::Step(0, 1.0)).unwrap().0;
        #[allow(deprecated)]
        let mut press = |state| {
            app.world_mut().entity_mut(plus).insert(state);
            app.update();
            app.world().resource::<Options>().rows[0].value
        };
        #[allow(deprecated)]
        let (down, up) = (DeprecatedInteraction::Pressed, DeprecatedInteraction::None);
        assert_eq!(press(down), 0.6);
        assert_eq!(press(up), 0.7);
    }
}
