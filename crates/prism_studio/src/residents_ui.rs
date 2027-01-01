//! The **Moradores** panel (Pavio V3): the residents of a project (`prism.residents`), alive.
//!
//! A project that has `assets/data/residents.json` gets, in this panel, the same book the game reads and a sandbox save beside it (a plain map): a **clock** (a day and an hour, with
//! the hours that matter one click away) and, for every resident, **where they are at that hour and what they are doing**, in the world or out of it, and the day of each one as the
//! book writes it. A resident can be made hurt or sent away to see what the book does with them, and the panel says **who is together** at that hour: the meetings a story can use.
//! The book is checked every time it is read (a post in a house, a place that is not in the book, a day that does not start at midnight are named).
//!
//! Nothing here touches the project's files or a game's save. *Reset* starts the sandbox again.

use std::path::Path;

use bevy::prelude::*;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::ButtonKind;
use prism_residents::{Book, MapStore, Mode};

use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::ui;

/// The Moradores panel's id.
pub const PANEL: &str = "studio.residents";

/// The hours the panel offers: the ones where a day of the book changes the most.
pub const HOURS: [f32; 6] = [2.0, 9.0, 13.0, 17.0, 20.0, 23.0];

/// What the panel's controls do.
#[derive(Clone, Debug, PartialEq)]
pub enum ResidentsCmd {
    /// Read the project's book again (and start the sandbox over).
    Reload,
    /// Start the sandbox over: the first day, nine o'clock, everybody well.
    Reset,
    /// Put the clock at an hour of the day.
    Hour(f32),
    /// Move the clock by hours (it goes over midnight to the next day or back to the one before).
    Step(f32),
    /// Put the clock at a day.
    Day(i64),
    /// Make a resident `normal`, `hurt` (resting all day) or `away` (out of the world).
    State(String, String),
}

/// The panel's state (`Studio.residents`).
pub struct ResidentsView {
    /// Moves when the page must be built again.
    pub rev: u64,
    pub book: Book,
    pub store: MapStore,
    pub day: i64,
    pub hour: f32,
    /// The project root the book was read from.
    pub root: String,
    pub loaded: bool,
    /// What went wrong reading the book, or that the project has none.
    pub error: String,
}

impl Default for ResidentsView {
    fn default() -> Self {
        Self {
            rev: 0,
            book: Book::default(),
            store: MapStore::default(),
            day: 1,
            hour: 9.0,
            root: String::new(),
            loaded: false,
            error: String::new(),
        }
    }
}

impl ResidentsView {
    /// Reads the book of a project; the sandbox starts on the first day, at nine, with everybody well.
    pub fn read(&mut self, root: &Path) {
        self.root = root.display().to_string();
        self.loaded = false;
        self.store = MapStore::default();
        (self.day, self.hour) = (1, 9.0);
        let Ok(text) = std::fs::read_to_string(root.join("assets/data/residents.json")) else {
            self.error =
                "This project has no book of residents (assets/data/residents.json).".into();
            return;
        };
        let mut book = Book::default();
        if let Err(e) = book.load(&text).and_then(|()| book.check()) {
            self.error = format!("The book of residents is wrong: {e}");
            return;
        }
        self.book = book;
        self.error.clear();
        self.loaded = true;
    }

    /// Where a resident is at the clock of the panel, in words ("the forge, beating iron"), or that they are not in the world.
    pub fn said(&self, id: &str) -> String {
        match self.book.here(&self.store, id, self.day, self.hour) {
            None => "not in the world".to_string(),
            Some(s) => format!(
                "{}, {}",
                self.book
                    .place(&s.place)
                    .map_or(s.place.clone(), |p| p.name.clone()),
                if s.doing.is_empty() {
                    "standing"
                } else {
                    &s.doing
                }
            ),
        }
    }

    /// Whether a resident is in the world at the clock of the panel.
    pub fn present(&self, id: &str) -> bool {
        self.book
            .here(&self.store, id, self.day, self.hour)
            .is_some()
    }

    /// The word of what a resident is now: normal, passing (on the days of their own), hurt or away.
    pub fn mode_word(&self, id: &str) -> &'static str {
        match self.book.state(&self.store, id) {
            Mode::Hurt => "hurt",
            Mode::Away => "away",
            _ => match self.book.get(id).and_then(|r| r.days.as_ref()) {
                Some(_) => "passing",
                None => "normal",
            },
        }
    }

    /// Who is together at the clock of the panel: one line a place, outdoors only, two or more.
    pub fn meetings(&self) -> Vec<String> {
        self.book
            .meetings(&self.store, self.day, self.hour)
            .into_iter()
            .map(|m| {
                format!(
                    "{}: {}",
                    self.book
                        .place(&m.place)
                        .map_or(m.place.clone(), |p| p.name.clone()),
                    m.ids
                        .iter()
                        .map(|i| self.name_of(i))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })
            .collect()
    }

    fn name_of(&self, id: &str) -> String {
        self.book
            .get(id)
            .map_or_else(|| id.to_string(), |r| r.name.clone())
    }

    /// The clock as text: "day 3, 9:00".
    pub fn clock(&self) -> String {
        format!(
            "day {}, {}:{:02}",
            self.day,
            self.hour as i32,
            ((self.hour.fract()) * 60.0).round() as i32 % 60
        )
    }
}

impl Studio {
    /// The Moradores panel's commands.
    pub fn run_residents(&mut self, c: &ResidentsCmd) {
        let root = self.session().map(|s| s.project().root().to_path_buf());
        let v = &mut self.residents;
        match c {
            ResidentsCmd::Reload => {
                if let Some(root) = root {
                    v.read(&root);
                }
            }
            ResidentsCmd::Reset => {
                v.store = MapStore::default();
                (v.day, v.hour) = (1, 9.0);
            }
            ResidentsCmd::Hour(h) => v.hour = h.rem_euclid(24.0),
            ResidentsCmd::Step(by) => {
                let total = v.hour + by;
                v.day = (v.day + (total / 24.0).floor() as i64).max(1);
                v.hour = total.rem_euclid(24.0);
            }
            ResidentsCmd::Day(d) => v.day = (*d).max(1),
            ResidentsCmd::State(id, state) => {
                let book = v.book.clone();
                book.set_state(&mut v.store, id, state);
            }
        }
        v.rev += 1;
    }
}

/// Reads the book when the panel is on screen and the project changed.
pub fn sync(world: &mut World) {
    let shown = world
        .get_resource::<crate::dock::DockState>()
        .is_some_and(|d| d.shown(PANEL));
    if !shown {
        return;
    }
    let root = {
        let studio = world.resource::<Studio>();
        studio.session().map(|s| s.project().root().to_path_buf())
    };
    let Some(root) = root else { return };
    let name = root.display().to_string();
    if world.resource::<Studio>().residents.root != name {
        let mut studio = world.resource_mut::<Studio>();
        studio.residents.read(&root);
        studio.residents.rev += 1;
    }
}

pub fn plugin(app: &mut App) {
    app.add_systems(Update, refresh);
}

#[derive(Component)]
struct ResidentsRoot {
    built: u64,
}

fn cmd(c: ResidentsCmd) -> StudioCommand {
    StudioCommand::Residents(c)
}

/// A button that carries its id as a `Name` too (the scripted check finds controls by it).
#[allow(clippy::too_many_arguments)]
fn btn(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    id: impl Into<std::borrow::Cow<'static, str>>,
    label: &str,
    icon: Option<Icon>,
    kind: ButtonKind,
    command: ResidentsCmd,
) -> Entity {
    let id: std::borrow::Cow<'static, str> = id.into();
    let e = ui::button(
        c,
        theme,
        parent,
        id.clone(),
        label,
        icon,
        None,
        kind,
        cmd(command),
        true,
    );
    c.entity(e).insert(Name::new(id));
    e
}

pub fn build_page(world: &mut World, body: Entity) {
    let rev = world.resource::<Studio>().residents.rev;
    let root = world
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                min_width: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ui::tid("studio.residents.root"),
            Name::new("studio.residents.root"),
            ResidentsRoot { built: rev },
            ChildOf(body),
        ))
        .id();
    fill(world, root);
}

fn refresh(world: &mut World) {
    let rev = world.resource::<Studio>().residents.rev;
    let stale: Vec<Entity> = world
        .query::<(Entity, &ResidentsRoot)>()
        .iter(world)
        .filter(|(_, r)| r.built != rev)
        .map(|(e, _)| e)
        .collect();
    for root in stale {
        let kids: Vec<Entity> = world
            .get::<Children>(root)
            .map(|c| c.iter().collect())
            .unwrap_or_default();
        for k in kids {
            world.entity_mut(k).despawn();
        }
        world.entity_mut(root).insert(ResidentsRoot { built: rev });
        fill(world, root);
    }
}

fn fill(world: &mut World, root: Entity) {
    world.resource_scope(|world: &mut World, studio: Mut<Studio>| {
        ui::build(world, |c, theme| {
            let v = &studio.residents;
            let scroll = ui::scroll_area(c, root);
            let body = c
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(8.0),
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                        ..default()
                    },
                    ui::tid("studio.residents.body"),
                    ChildOf(scroll),
                ))
                .id();
            if studio.session().is_none() {
                ui::note(
                    c,
                    theme,
                    body,
                    TextRole::Body,
                    token::TEXT_SECONDARY,
                    "Open a project to see its residents.",
                );
                return;
            }
            head(c, theme, body, v);
            if !v.loaded {
                let n = ui::note(
                    c,
                    theme,
                    body,
                    TextRole::Body,
                    token::TEXT_SECONDARY,
                    v.error.clone(),
                );
                c.entity(n).insert(Name::new("studio.residents.error"));
                return;
            }
            clock(c, theme, body, v);
            list(c, theme, body, v);
            together(c, theme, body, v);
        });
    });
}

fn head(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &ResidentsView) {
    let row = c
        .spawn((
            Node {
                column_gap: Val::Px(6.0),
                align_items: AlignItems::Center,
                flex_wrap: FlexWrap::Wrap,
                row_gap: Val::Px(4.0),
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    btn(
        c,
        theme,
        row,
        "studio.residents.reload",
        "Read again",
        Some(Icon::Refresh),
        ButtonKind::Ghost,
        ResidentsCmd::Reload,
    );
    let wide = ui::button(
        c,
        theme,
        row,
        "studio.residents.maximise",
        "Wide",
        Some(Icon::Maximize),
        None,
        ButtonKind::Ghost,
        StudioCommand::Dock(crate::dock::DockCmd::Maximise),
        true,
    );
    c.entity(wide)
        .insert(Name::new("studio.residents.maximise"));
    if v.loaded {
        btn(
            c,
            theme,
            row,
            "studio.residents.reset",
            "Reset",
            None,
            ButtonKind::Ghost,
            ResidentsCmd::Reset,
        );
        let here = v.book.residents.iter().filter(|r| v.present(&r.id)).count();
        let sum = format!(
            "{} residents · {} places · {} in the world now",
            v.book.residents.len(),
            v.book.places.len(),
            here
        );
        let l = ui::label(
            c,
            theme,
            row,
            TextRole::SmallStrong,
            token::TEXT_SECONDARY,
            sum,
        );
        c.entity(l).insert(Name::new("studio.residents.sum"));
    }
}

fn section_title(c: &mut Commands, theme: &PrismTheme, parent: Entity, text: &str) {
    let l = ui::label(
        c,
        theme,
        parent,
        TextRole::SmallStrong,
        token::TEXT_SECONDARY,
        text,
    );
    c.entity(l).insert(Node {
        margin: UiRect::top(Val::Px(6.0)),
        ..default()
    });
}

fn clock(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &ResidentsView) {
    section_title(c, theme, parent, "The clock");
    let row = c
        .spawn((
            Node {
                column_gap: Val::Px(6.0),
                align_items: AlignItems::Center,
                flex_wrap: FlexWrap::Wrap,
                row_gap: Val::Px(4.0),
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    btn(
        c,
        theme,
        row,
        "studio.residents.day_back",
        "Day −",
        None,
        ButtonKind::Ghost,
        ResidentsCmd::Day(v.day - 1),
    );
    btn(
        c,
        theme,
        row,
        "studio.residents.hour_back",
        "Hour −",
        None,
        ButtonKind::Ghost,
        ResidentsCmd::Step(-1.0),
    );
    let l = ui::label(
        c,
        theme,
        row,
        TextRole::BodyStrong,
        token::TEXT_PRIMARY,
        v.clock(),
    );
    c.entity(l).insert(Name::new("studio.residents.clock"));
    btn(
        c,
        theme,
        row,
        "studio.residents.hour_fwd",
        "Hour +",
        None,
        ButtonKind::Ghost,
        ResidentsCmd::Step(1.0),
    );
    btn(
        c,
        theme,
        row,
        "studio.residents.day_fwd",
        "Day +",
        None,
        ButtonKind::Ghost,
        ResidentsCmd::Day(v.day + 1),
    );
    let hours = c
        .spawn((
            Node {
                column_gap: Val::Px(6.0),
                align_items: AlignItems::Center,
                flex_wrap: FlexWrap::Wrap,
                row_gap: Val::Px(4.0),
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    for h in HOURS {
        btn(
            c,
            theme,
            hours,
            format!("studio.residents.at.{}", h as i32),
            &format!("{}h", h as i32),
            None,
            ButtonKind::Ghost,
            ResidentsCmd::Hour(h),
        );
    }
}

fn list(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &ResidentsView) {
    section_title(c, theme, parent, "Where they are, and the day of each");
    for r in &v.book.residents {
        let card = c
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(2.0),
                    padding: UiRect::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(theme.color(token::SURFACE_RAISED)),
                Name::new("studio.residents.card"),
                ChildOf(parent),
            ))
            .id();
        let top = c
            .spawn((
                Node {
                    column_gap: Val::Px(8.0),
                    row_gap: Val::Px(4.0),
                    align_items: AlignItems::Center,
                    flex_wrap: FlexWrap::Wrap,
                    ..default()
                },
                ChildOf(card),
            ))
            .id();
        ui::label(
            c,
            theme,
            top,
            TextRole::BodyStrong,
            token::TEXT_PRIMARY,
            r.name.clone(),
        );
        ui::label(
            c,
            theme,
            top,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!("{} · {}", r.job, v.mode_word(&r.id)),
        );
        let colour = if v.present(&r.id) {
            token::TEXT_PRIMARY
        } else {
            token::TEXT_TERTIARY
        };
        let l = ui::label(c, theme, top, TextRole::SmallStrong, colour, v.said(&r.id));
        c.entity(l)
            .insert(Name::new(format!("studio.residents.where.{}", r.id)));
        for (state, label) in [("", "Well"), ("hurt", "Hurt"), ("away", "Away")] {
            btn(
                c,
                theme,
                top,
                format!(
                    "studio.residents.state.{}.{}",
                    r.id,
                    if state.is_empty() { "normal" } else { state }
                ),
                label,
                None,
                ButtonKind::Ghost,
                ResidentsCmd::State(r.id.clone(), state.to_string()),
            );
        }
        for line in v.book.day_lines(&r.id) {
            let l = ui::label(
                c,
                theme,
                card,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                line,
            );
            c.entity(l).insert(Name::new("studio.residents.leg"));
        }
    }
}

fn together(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &ResidentsView) {
    section_title(c, theme, parent, "Who is together now");
    let lines = v.meetings();
    if lines.is_empty() {
        let l = ui::note(
            c,
            theme,
            parent,
            TextRole::Small,
            token::TEXT_SECONDARY,
            "Nobody is with anybody at this hour.",
        );
        c.entity(l).insert(Name::new("studio.residents.meeting"));
    }
    for line in lines {
        let l = ui::note(
            c,
            theme,
            parent,
            TextRole::Small,
            token::TEXT_SECONDARY,
            line,
        );
        c.entity(l).insert(Name::new("studio.residents.meeting"));
    }
}
