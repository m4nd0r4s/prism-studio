//! The **Segredos** panel (Pavio M6 B): the secrets of a project (`prism.secrets`), alive.
//!
//! A project that has `assets/data/secrets.json` gets, in this panel, the same book the game reads and a sandbox save beside it (a plain map): every secret with its
//! kind, its spot, the **three states** (unknown, rumour, found) and the **graph of clues** (what makes it a rumour, what finding it points to), and a way to **play
//! it through**: *Try* on a clue does what the player does (hears the words, looks at the small thing, reads the sheet, lets the trade notice), *Look* stands at the
//! spot and looks closely, *Find* finds it. The numbers and the rules are the crate's own, not a copy: the panel is how a designer sees that the chain can be walked.
//!
//! Nothing here touches the project's files or a game's save. *Reset* starts the sandbox again.

use std::path::Path;

use bevy::prelude::*;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::ButtonKind;
use prism_secrets::{Book, FOUND, MapStore, RUMOUR, UNKNOWN};

use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::ui;

/// The Segredos panel's id.
pub const PANEL: &str = "studio.secrets";

/// What the panel's controls do.
#[derive(Clone, Debug, PartialEq)]
pub enum SecretsCmd {
    /// Read the project's book again (and start the sandbox over).
    Reload,
    /// Start the sandbox over: every secret unknown.
    Reset,
    /// Do what the player does for clue `i` of a secret: hear the words, look at the small thing, read the sheet, let the trade notice.
    Try(String, usize),
    /// Stand at the spot of a secret and look closely.
    Look(String),
    /// Find a secret (a chest opened, a door used) and reveal what it points to.
    Find(String),
}

/// The panel's state (`Studio.secrets`).
pub struct SecretsView {
    /// Moves when the page must be built again.
    pub rev: u64,
    pub book: Book,
    pub store: MapStore,
    /// The project root the book was read from.
    pub root: String,
    pub loaded: bool,
    /// What went wrong reading the book, or that the project has none.
    pub error: String,
    /// What the last tries said, newest last.
    pub says: Vec<String>,
}

impl Default for SecretsView {
    fn default() -> Self {
        Self {
            rev: 0,
            book: Book::default(),
            store: MapStore::default(),
            root: String::new(),
            loaded: false,
            error: String::new(),
            says: vec![],
        }
    }
}

impl SecretsView {
    /// Reads the book of a project; the sandbox starts with nothing known.
    pub fn read(&mut self, root: &Path) {
        self.root = root.display().to_string();
        self.loaded = false;
        self.says.clear();
        let Ok(text) = std::fs::read_to_string(root.join("assets/data/secrets.json")) else {
            self.error = "This project has no book of secrets (assets/data/secrets.json).".into();
            return;
        };
        let mut book = Book::default();
        if let Err(e) = book.load(&text).and_then(|()| book.check()) {
            self.error = format!("The book of secrets is wrong: {e}");
            return;
        }
        self.book = book;
        self.store = MapStore::default();
        self.error.clear();
        self.loaded = true;
    }

    pub fn state(&self, id: &str) -> u8 {
        self.book.state(&self.store, id)
    }

    /// The word of a state.
    pub fn state_word(&self, id: &str) -> &'static str {
        match self.state(id) {
            FOUND => "found",
            RUMOUR => "rumour",
            _ => "unknown",
        }
    }

    /// Can the clue be tried now (what the secret needs and what the clue needs are found)?
    pub fn clue_open(&self, id: &str, i: usize) -> bool {
        self.book.get(id).is_some_and(|s| {
            self.book.open(&self.store, s)
                && s.clues
                    .get(i)
                    .is_some_and(|c| c.needs.iter().all(|n| self.state(n) == FOUND))
        })
    }

    /// Every secret in the order a player could come to know it, chasing only clues and finds from nothing: the walk `check` proves, in steps.
    pub fn walk(&self) -> Vec<String> {
        let mut book = self.book.clone();
        let mut store = MapStore::default();
        let mut order: Vec<String> = vec![];
        loop {
            let mut moved = false;
            for sec in book.secrets.clone() {
                if book.state(&store, &sec.id) == UNKNOWN
                    && book.open(&store, &sec)
                    && sec
                        .clues
                        .iter()
                        .any(|c| c.needs.iter().all(|n| book.state(&store, n) == FOUND))
                {
                    book.rumour(&mut store, &sec.id);
                }
                if book.state(&store, &sec.id) == RUMOUR && book.open(&store, &sec) {
                    book.find(&mut store, &sec.id);
                    order.push(sec.id.clone());
                    moved = true;
                }
            }
            if !moved {
                break;
            }
        }
        order
    }

    fn say(&mut self, text: String) {
        self.says.push(text);
        let keep = self.says.len().saturating_sub(8);
        self.says.drain(..keep);
    }

    fn name_of(&self, id: &str) -> String {
        self.book
            .get(id)
            .map_or_else(|| id.to_string(), |s| s.name.clone())
    }

    fn names_of(&self, ids: &[String]) -> String {
        ids.iter()
            .map(|n| self.name_of(n))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

impl Studio {
    /// The Segredos panel's commands.
    pub fn run_secrets(&mut self, c: &SecretsCmd) {
        let root = self.session().map(|s| s.project().root().to_path_buf());
        let v = &mut self.secrets;
        match c {
            SecretsCmd::Reload => {
                if let Some(root) = root {
                    v.read(&root);
                }
            }
            SecretsCmd::Reset => {
                v.store = MapStore::default();
                v.says.clear();
            }
            SecretsCmd::Try(id, i) => {
                let Some(clue) = v.book.get(id).and_then(|s| s.clues.get(*i)).cloned() else {
                    return;
                };
                if !v.clue_open(id, *i) {
                    v.say(format!(
                        "The clue waits for what it needs ({}).",
                        clue.needs.join(", ")
                    ));
                } else {
                    let (book, mut store) = (v.book.clone(), v.store.clone());
                    let news = match clue.how.as_str() {
                        "said" => {
                            book.hear(&mut store, clue.words.first().map_or("", String::as_str))
                        }
                        "sheet" => book.sheet(
                            &mut store,
                            &clue.words.iter().map(String::as_str).collect::<Vec<_>>(),
                        ),
                        "craft" => book.craft(&mut store, &clue.trade, clue.rank),
                        _ => {
                            let [x, z] = clue.at.unwrap_or_default();
                            book.see(&mut store, x, z)
                                .filter(|s| s.news)
                                .map(|s| vec![s.id])
                                .unwrap_or_default()
                        }
                    };
                    v.store = store;
                    let line = if news.is_empty() {
                        format!("{}: nothing new.", clue.how)
                    } else {
                        format!("{}: {} is a rumour now.", clue.how, v.names_of(&news))
                    };
                    v.say(line);
                }
            }
            SecretsCmd::Look(id) => {
                let Some(at) = v.book.get(id).map(|s| s.at) else {
                    return;
                };
                let (mut book, mut store) = (v.book.clone(), v.store.clone());
                let found = book.look(&mut store, at[0], at[1]);
                let revealed = book.revealed.clone();
                v.store = store;
                let line = match found {
                    Some(f) if revealed.is_empty() => {
                        format!("Looking closely at {}: found.", v.name_of(&f))
                    }
                    Some(f) => format!(
                        "Looking closely at {}: found, and it points to {}.",
                        v.name_of(&f),
                        v.names_of(&revealed)
                    ),
                    None => format!(
                        "Nothing to look at in {}: it is not a rumour yet.",
                        v.name_of(id)
                    ),
                };
                v.say(line);
            }
            SecretsCmd::Find(id) => {
                let (mut book, mut store) = (v.book.clone(), v.store.clone());
                let revealed = book.find(&mut store, id);
                v.store = store;
                let line = if revealed.is_empty() {
                    format!("{} found.", v.name_of(id))
                } else {
                    format!(
                        "{} found, it points to {}.",
                        v.name_of(id),
                        v.names_of(&revealed)
                    )
                };
                v.say(line);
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
    if world.resource::<Studio>().secrets.root != name {
        let mut studio = world.resource_mut::<Studio>();
        studio.secrets.read(&root);
        studio.secrets.rev += 1;
    }
}

pub fn plugin(app: &mut App) {
    app.add_systems(Update, refresh);
}

#[derive(Component)]
struct SecretsRoot {
    built: u64,
}

fn cmd(c: SecretsCmd) -> StudioCommand {
    StudioCommand::Secrets(c)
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
    command: SecretsCmd,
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
    let rev = world.resource::<Studio>().secrets.rev;
    let root = world
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                min_width: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ui::tid("studio.secrets.root"),
            Name::new("studio.secrets.root"),
            SecretsRoot { built: rev },
            ChildOf(body),
        ))
        .id();
    fill(world, root);
}

fn refresh(world: &mut World) {
    let rev = world.resource::<Studio>().secrets.rev;
    let stale: Vec<Entity> = world
        .query::<(Entity, &SecretsRoot)>()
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
        world.entity_mut(root).insert(SecretsRoot { built: rev });
        fill(world, root);
    }
}

fn fill(world: &mut World, root: Entity) {
    world.resource_scope(|world: &mut World, studio: Mut<Studio>| {
        ui::build(world, |c, theme| {
            let v = &studio.secrets;
            let scroll = ui::scroll_area(c, root);
            let body = c
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(8.0),
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                        ..default()
                    },
                    ui::tid("studio.secrets.body"),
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
                    "Open a project to see its secrets.",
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
                c.entity(n).insert(Name::new("studio.secrets.error"));
                return;
            }
            list(c, theme, body, v);
            walk(c, theme, body, v);
            if !v.says.is_empty() {
                section_title(c, theme, body, "What the tries said");
                for s in &v.says {
                    let l = ui::note(
                        c,
                        theme,
                        body,
                        TextRole::Small,
                        token::TEXT_SECONDARY,
                        s.clone(),
                    );
                    c.entity(l).insert(Name::new("studio.secrets.said"));
                }
            }
        });
    });
}

fn head(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &SecretsView) {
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
        "studio.secrets.reload",
        "Read again",
        Some(Icon::Refresh),
        ButtonKind::Ghost,
        SecretsCmd::Reload,
    );
    let wide = ui::button(
        c,
        theme,
        row,
        "studio.secrets.maximise",
        "Wide",
        Some(Icon::Maximize),
        None,
        ButtonKind::Ghost,
        StudioCommand::Dock(crate::dock::DockCmd::Maximise),
        true,
    );
    c.entity(wide).insert(Name::new("studio.secrets.maximise"));
    if v.loaded {
        btn(
            c,
            theme,
            row,
            "studio.secrets.reset",
            "Reset",
            None,
            ButtonKind::Ghost,
            SecretsCmd::Reset,
        );
        let sum = format!(
            "{} secrets · {} unknown · {} rumour · {} found",
            v.book.secrets.len(),
            v.book.count_in(&v.store, UNKNOWN),
            v.book.count_in(&v.store, RUMOUR),
            v.book.count_in(&v.store, FOUND)
        );
        let l = ui::label(
            c,
            theme,
            row,
            TextRole::SmallStrong,
            token::TEXT_SECONDARY,
            sum,
        );
        c.entity(l).insert(Name::new("studio.secrets.sum"));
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

fn list(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &SecretsView) {
    section_title(c, theme, parent, "Secrets and their clues");
    for sec in &v.book.secrets {
        let state = v.state(&sec.id);
        let card = c
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(2.0),
                    padding: UiRect::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(theme.color(token::SURFACE_RAISED)),
                Name::new("studio.secrets.card"),
                ChildOf(parent),
            ))
            .id();
        let top = ui::hbox(c, card, 8.0);
        ui::label(
            c,
            theme,
            top,
            TextRole::BodyStrong,
            token::TEXT_PRIMARY,
            sec.name.clone(),
        );
        ui::label(
            c,
            theme,
            top,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!("{} · {:.0}, {:.0}", sec.kind, sec.at[0], sec.at[1]),
        );
        let colour = match state {
            FOUND => token::TEXT_PRIMARY,
            RUMOUR => token::STATUS_WARNING,
            _ => token::TEXT_TERTIARY,
        };
        let l = ui::label(
            c,
            theme,
            top,
            TextRole::SmallStrong,
            colour,
            v.state_word(&sec.id),
        );
        c.entity(l)
            .insert(Name::new(format!("studio.secrets.state.{}", sec.id)));
        btn(
            c,
            theme,
            top,
            format!("studio.secrets.look.{}", sec.id),
            "Look",
            None,
            ButtonKind::Ghost,
            SecretsCmd::Look(sec.id.clone()),
        );
        btn(
            c,
            theme,
            top,
            format!("studio.secrets.find.{}", sec.id),
            "Find",
            None,
            ButtonKind::Ghost,
            SecretsCmd::Find(sec.id.clone()),
        );
        if !sec.needs.is_empty() {
            ui::label(
                c,
                theme,
                card,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                format!("waits for {}", v.names_of(&sec.needs)),
            );
        }
        for (i, line) in v.book.clue_lines(&sec.id).iter().enumerate() {
            let row = ui::hbox(c, card, 6.0);
            if i < sec.clues.len() {
                btn(
                    c,
                    theme,
                    row,
                    format!("studio.secrets.try.{}.{i}", sec.id),
                    "Try",
                    None,
                    ButtonKind::Ghost,
                    SecretsCmd::Try(sec.id.clone(), i),
                );
            }
            let l = ui::label(
                c,
                theme,
                row,
                TextRole::Small,
                token::TEXT_SECONDARY,
                line.clone(),
            );
            c.entity(l).insert(Name::new("studio.secrets.clue"));
        }
        if !sec.reveals.is_empty() {
            let l = ui::label(
                c,
                theme,
                card,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                format!("finding it points to {}", v.names_of(&sec.reveals)),
            );
            c.entity(l).insert(Name::new("studio.secrets.reveals"));
        }
    }
}

fn walk(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &SecretsView) {
    section_title(c, theme, parent, "A player can know them in this order");
    let line = v
        .walk()
        .iter()
        .map(|id| v.name_of(id))
        .collect::<Vec<_>>()
        .join("  →  ");
    let l = ui::note(
        c,
        theme,
        parent,
        TextRole::Small,
        token::TEXT_SECONDARY,
        line,
    );
    c.entity(l).insert(Name::new("studio.secrets.walk"));
}
