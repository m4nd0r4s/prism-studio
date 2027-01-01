//! The **Trama** panel (Pavio V7): what a town knows of the player, and how it gets told wrong (`prism.trama`), alive.
//!
//! A project that has `assets/data/trama.json` gets, in this panel, the same book the game reads and a sandbox save beside it (a plain map): the **deeds** the book knows (one click makes
//! one: it is seen by the first person of the book), **a day of talk** (everybody in one place, every hour, with the error rate the panel says), and for every person **what they believe**
//! of the player, the true version beside it and a mark where theirs differs, with what that does to a name. The **signs** of the pressure of the wilds can be tried at three levels.
//! The book is checked every time it is read.
//!
//! Nothing here touches the project's files or a game's save. *Reset* starts the sandbox again.

use std::path::Path;

use bevy::prelude::*;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::ButtonKind;
use prism_trama::{Book, HERO, MapStore, NewFact, Presence};

use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::ui;

/// The Trama panel's id.
pub const PANEL: &str = "studio.trama";

/// The pressures the panel offers for the signs.
pub const LEVELS: [f32; 3] = [0.1, 0.5, 0.9];

/// What the panel's controls do.
#[derive(Clone, Debug, PartialEq)]
pub enum TramaCmd {
    /// Read the project's book again (and start the sandbox over).
    Reload,
    /// Start the sandbox over: no deeds, the error rate of the book.
    Reset,
    /// Make a deed of that kind, seen by the first person of the book.
    Deed(String),
    /// Talk for this many days (everybody in one place, every hour).
    Talk(i64),
    /// The error rate of the tellings: `None` is the book's own.
    Error(Option<f32>),
    /// Look at the signs of a pressure.
    Signs(f32),
}

/// The panel's state (`Studio.trama`).
pub struct TramaView {
    /// Moves when the page must be built again.
    pub rev: u64,
    pub book: Book,
    pub store: MapStore,
    pub day: i64,
    pub error: Option<f32>,
    pub level: f32,
    /// What the last talk did, a line each.
    pub told: Vec<String>,
    /// The project root the book was read from.
    pub root: String,
    pub loaded: bool,
    /// What went wrong reading the book, or that the project has none.
    pub problem: String,
}

impl Default for TramaView {
    fn default() -> Self {
        Self {
            rev: 0,
            book: Book::default(),
            store: MapStore::default(),
            day: 1,
            error: None,
            level: 0.1,
            told: vec![],
            root: String::new(),
            loaded: false,
            problem: String::new(),
        }
    }
}

impl TramaView {
    /// Reads the book of a project; the sandbox starts without a deed.
    pub fn read(&mut self, root: &Path) {
        self.root = root.display().to_string();
        self.loaded = false;
        self.store = MapStore::default();
        (self.day, self.error, self.told) = (1, None, vec![]);
        let Ok(text) = std::fs::read_to_string(root.join("assets/data/trama.json")) else {
            self.problem = "This project has no book of the Trama (assets/data/trama.json).".into();
            return;
        };
        let mut book = Book::default();
        if let Err(e) = book.load(&text).and_then(|()| book.check()) {
            self.problem = format!("The book of the Trama is wrong: {e}");
            return;
        }
        self.book = book;
        self.problem.clear();
        self.loaded = true;
    }

    /// The error rate in force: the panel's, else the book's.
    pub fn rate(&self) -> f32 {
        self.error.unwrap_or(self.book.error)
    }

    /// The ids of the people the tellings run between: the ones that are not the keeper.
    pub fn talkers(&self) -> Vec<String> {
        self.book
            .people
            .iter()
            .filter(|(_, p)| !p.keeper)
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// What a deed of that kind is made of in the sandbox: its subject word, a count, its note.
    fn made(&self, kind: &str) -> NewFact {
        let what = match kind {
            "kill" | "quest" | "death" => "moss_boar",
            "order_late" => "late_order",
            "order_done" | "order_refused" => "order",
            "stall_sale" => "sale",
            "archive_page" => "page",
            "burn_life" => "life",
            "slept" => "night",
            "gate_held" | "gate_broken" => "gate",
            other => other,
        };
        let note = self
            .book
            .kinds
            .get(kind)
            .and_then(|k| k.notes.keys().next().cloned())
            .unwrap_or_default();
        let witness = self.talkers().first().cloned().unwrap_or_default();
        let trade = self
            .book
            .people
            .get(&witness)
            .map(|p| p.trade.clone())
            .unwrap_or_default();
        NewFact {
            kind: kind.into(),
            actor: HERO.into(),
            what: what.into(),
            count: 2,
            place: "square".into(),
            day: self.day,
            hour: 9.0,
            witnesses: vec![witness],
            cause: "the panel".into(),
            note,
            trade,
        }
    }
}

impl Studio {
    /// The Trama panel's commands.
    pub fn run_trama(&mut self, c: &TramaCmd) {
        let root = self.session().map(|s| s.project().root().to_path_buf());
        let v = &mut self.trama;
        match c {
            TramaCmd::Reload => {
                if let Some(root) = root {
                    v.read(&root);
                }
            }
            TramaCmd::Reset => {
                v.store = MapStore::default();
                (v.day, v.told) = (1, vec![]);
            }
            TramaCmd::Deed(kind) => {
                let f = v.made(kind);
                let book = v.book.clone();
                match book.record(&mut v.store, f) {
                    Ok(id) => v.told = vec![format!("a deed was made: fact {id}, {kind}")],
                    Err(e) => v.told = vec![format!("the deed was refused: {e}")],
                }
            }
            TramaCmd::Talk(days) => {
                let book = v.book.clone();
                let around: Vec<Presence> = v
                    .talkers()
                    .into_iter()
                    .map(|id| Presence {
                        id,
                        place: "square".into(),
                        at: [0.0, 0.0],
                    })
                    .collect();
                let rate = v.rate();
                let mut lines = vec![];
                for _ in 0..*days {
                    for hour in 0..24 {
                        for t in
                            book.spread_with(&mut v.store, v.day, hour as f32 + 0.5, &around, rate)
                        {
                            lines.push(t.line());
                        }
                    }
                    v.day += 1;
                }
                v.told = lines;
            }
            TramaCmd::Error(rate) => v.error = *rate,
            TramaCmd::Signs(level) => v.level = *level,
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
    if world.resource::<Studio>().trama.root != name {
        let mut studio = world.resource_mut::<Studio>();
        studio.trama.read(&root);
        studio.trama.rev += 1;
    }
}

pub fn plugin(app: &mut App) {
    app.add_systems(Update, refresh);
}

#[derive(Component)]
struct TramaRoot {
    built: u64,
}

fn cmd(c: TramaCmd) -> StudioCommand {
    StudioCommand::Trama(c)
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
    command: TramaCmd,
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
    let rev = world.resource::<Studio>().trama.rev;
    let root = world
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                min_width: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ui::tid("studio.trama.root"),
            Name::new("studio.trama.root"),
            TramaRoot { built: rev },
            ChildOf(body),
        ))
        .id();
    fill(world, root);
}

fn refresh(world: &mut World) {
    let rev = world.resource::<Studio>().trama.rev;
    let stale: Vec<Entity> = world
        .query::<(Entity, &TramaRoot)>()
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
        world.entity_mut(root).insert(TramaRoot { built: rev });
        fill(world, root);
    }
}

fn fill(world: &mut World, root: Entity) {
    world.resource_scope(|world: &mut World, studio: Mut<Studio>| {
        ui::build(world, |c, theme| {
            let v = &studio.trama;
            let scroll = ui::scroll_area(c, root);
            let body = c
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(8.0),
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                        ..default()
                    },
                    ui::tid("studio.trama.body"),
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
                    "Open a project to see its Trama.",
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
                    v.problem.clone(),
                );
                c.entity(n).insert(Name::new("studio.trama.error"));
                return;
            }
            deeds(c, theme, body, v);
            talk(c, theme, body, v);
            people(c, theme, body, v);
            signs(c, theme, body, v);
        });
    });
}

fn row(c: &mut Commands, parent: Entity) -> Entity {
    c.spawn((
        Node {
            column_gap: Val::Px(6.0),
            align_items: AlignItems::Center,
            flex_wrap: FlexWrap::Wrap,
            row_gap: Val::Px(4.0),
            ..default()
        },
        ChildOf(parent),
    ))
    .id()
}

fn head(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &TramaView) {
    let r = row(c, parent);
    btn(
        c,
        theme,
        r,
        "studio.trama.reload",
        "Read again",
        Some(Icon::Refresh),
        ButtonKind::Ghost,
        TramaCmd::Reload,
    );
    let wide = ui::button(
        c,
        theme,
        r,
        "studio.trama.maximise",
        "Wide",
        Some(Icon::Maximize),
        None,
        ButtonKind::Ghost,
        StudioCommand::Dock(crate::dock::DockCmd::Maximise),
        true,
    );
    c.entity(wide).insert(Name::new("studio.trama.maximise"));
    if v.loaded {
        btn(
            c,
            theme,
            r,
            "studio.trama.reset",
            "Reset",
            None,
            ButtonKind::Ghost,
            TramaCmd::Reset,
        );
        let sum = format!(
            "{} people · {} kinds of deed · {} deeds made · {} tellings",
            v.book.people.len(),
            v.book.kinds.len(),
            v.book.facts(&v.store).len(),
            v.book.told_count(&v.store)
        );
        let l = ui::label(
            c,
            theme,
            r,
            TextRole::SmallStrong,
            token::TEXT_SECONDARY,
            sum,
        );
        c.entity(l).insert(Name::new("studio.trama.sum"));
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

fn deeds(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &TramaView) {
    section_title(
        c,
        theme,
        parent,
        "A deed of the player, seen by the first person of the book",
    );
    let r = row(c, parent);
    for kind in v.book.kinds.keys() {
        btn(
            c,
            theme,
            r,
            format!("studio.trama.deed.{kind}"),
            &kind.replace('_', " "),
            None,
            ButtonKind::Ghost,
            TramaCmd::Deed(kind.clone()),
        );
    }
    for line in v.book.archive_lines(&v.store) {
        let l = ui::note(
            c,
            theme,
            parent,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            line,
        );
        c.entity(l).insert(Name::new("studio.trama.fact"));
    }
}

fn talk(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &TramaView) {
    section_title(c, theme, parent, "Talk");
    let r = row(c, parent);
    for (id, label, rate) in [
        ("book", "Error as the book says", None),
        ("never", "Never wrong", Some(0.0)),
        ("always", "Always wrong", Some(1.0)),
    ] {
        let kind = if v.error == rate {
            ButtonKind::Primary
        } else {
            ButtonKind::Ghost
        };
        btn(
            c,
            theme,
            r,
            format!("studio.trama.error.{id}"),
            label,
            None,
            kind,
            TramaCmd::Error(rate),
        );
    }
    let l = ui::label(
        c,
        theme,
        r,
        TextRole::SmallStrong,
        token::TEXT_PRIMARY,
        format!("error {:.0}%", v.rate() * 100.0),
    );
    c.entity(l).insert(Name::new("studio.trama.rate"));
    let t = row(c, parent);
    btn(
        c,
        theme,
        t,
        "studio.trama.talk",
        "A day of talk",
        None,
        ButtonKind::Primary,
        TramaCmd::Talk(1),
    );
    let l = ui::label(
        c,
        theme,
        t,
        TextRole::SmallStrong,
        token::TEXT_PRIMARY,
        format!("day {}", v.day),
    );
    c.entity(l).insert(Name::new("studio.trama.day"));
    for line in v.told.iter().take(14) {
        let l = ui::note(
            c,
            theme,
            parent,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            line.clone(),
        );
        c.entity(l).insert(Name::new("studio.trama.told"));
    }
}

fn people(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &TramaView) {
    section_title(c, theme, parent, "What each one believes of the player");
    for (id, p) in &v.book.people {
        let card = c
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(2.0),
                    padding: UiRect::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(theme.color(token::SURFACE_RAISED)),
                Name::new("studio.trama.card"),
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
            p.name.clone(),
        );
        let trade = if p.trade.is_empty() {
            String::new()
        } else {
            format!(" · {}", p.trade)
        };
        ui::label(
            c,
            theme,
            top,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!(
                "{}{}{}",
                p.voice,
                trade,
                if p.keeper {
                    " · keeper of the truth"
                } else {
                    ""
                }
            ),
        );
        let opinion = v.book.opinion(&v.store, id);
        let l = ui::label(
            c,
            theme,
            top,
            TextRole::SmallStrong,
            token::TEXT_SECONDARY,
            format!("opinion {opinion}"),
        );
        c.entity(l)
            .insert(Name::new(format!("studio.trama.opinion.{id}")));
        for t in v.book.thinks(&v.store, id) {
            let line = if t.differs {
                format!("{}   ≠   the Archive: {}", t.text, t.truth)
            } else {
                t.text.clone()
            };
            let colour = if t.differs {
                token::TEXT_PRIMARY
            } else {
                token::TEXT_SECONDARY
            };
            let l = ui::note(c, theme, card, TextRole::Small, colour, line);
            c.entity(l).insert(Name::new(if t.differs {
                format!("studio.trama.wrong.{id}")
            } else {
                format!("studio.trama.right.{id}")
            }));
        }
    }
}

fn signs(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &TramaView) {
    section_title(c, theme, parent, "The signs of the pressure of the wilds");
    let r = row(c, parent);
    for level in LEVELS {
        let kind = if (v.level - level).abs() < 0.01 {
            ButtonKind::Primary
        } else {
            ButtonKind::Ghost
        };
        btn(
            c,
            theme,
            r,
            format!("studio.trama.level.{}", (level * 100.0) as i32),
            &format!("{:.0}%", level * 100.0),
            None,
            kind,
            TramaCmd::Signs(level),
        );
    }
    if let Some(s) = v.book.sign(v.level) {
        let l = ui::label(
            c,
            theme,
            r,
            TextRole::SmallStrong,
            token::TEXT_PRIMARY,
            format!("{} · {}", s.id, s.tags.join(", ")),
        );
        c.entity(l).insert(Name::new("studio.trama.sign"));
        for line in &s.lines {
            let l = ui::note(
                c,
                theme,
                parent,
                TextRole::Small,
                token::TEXT_SECONDARY,
                line.clone(),
            );
            c.entity(l).insert(Name::new("studio.trama.sign_line"));
        }
    }
}
