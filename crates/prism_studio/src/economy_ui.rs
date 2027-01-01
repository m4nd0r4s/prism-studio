//! The **Mercado** panel (Pavio M5 A): the market of a project (`prism.market`), alive.
//!
//! A project that has `assets/data/market/{goods,towns,shops}.json` gets, in this panel, the same book the game reads and a sandbox ledger beside it
//! (a plain map for a save): the **ledger** of the town (each buyer's purse today and what he holds, each counter's stock), the facts of the day
//! (rain, a harvest, a hunt) and the day to move on, and the **calculator**: how much a good is worth today for each buyer, with every reason
//! written, and *Sell 1* / *Sell 6* to see the price fall and the purse run out. The numbers are the crate's own, not a copy.
//!
//! Nothing here touches the project's files or a game's save: the panel plays on its own ledger. *Reset* starts it again.

use std::path::Path;

use bevy::prelude::*;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::ButtonKind;
use prism_market::{Class, MapStore, Market};

use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::ui;

/// The Mercado panel's id.
pub const PANEL: &str = "studio.economy";

/// The qualities the calculator offers: the word and the number the crate reads (0 to 1).
pub const QUALITIES: [(&str, f32); 4] = [
    ("poor", 0.15),
    ("fair", 0.5),
    ("fine", 0.8),
    ("excellent", 1.0),
];

/// What the panel's controls do.
#[derive(Clone, Debug, PartialEq)]
pub enum EconomyCmd {
    /// Read the project's market files again (and start the ledger over).
    Reload,
    /// Start the ledger over: day 1, no fact, purses full, shelves full.
    Reset,
    /// Let this many days go by.
    Day(i64),
    /// Switch a fact of the game on or off.
    Fact(String),
    /// The good the calculator reads.
    Good(String),
    /// The quality the calculator reads (an index of [`QUALITIES`]).
    Quality(usize),
    /// Sell this many units of the good to a buyer.
    Sell(String, u32),
}

/// The panel's state (`Studio.economy`).
pub struct EconomyView {
    /// Moves when the page must be built again.
    pub rev: u64,
    pub market: Market,
    pub store: MapStore,
    /// The project root the book was read from.
    pub root: String,
    pub loaded: bool,
    /// What went wrong reading the book, or that the project has none.
    pub error: String,
    pub good: String,
    pub quality: usize,
    /// What the last sales said, newest last.
    pub says: Vec<String>,
}

impl Default for EconomyView {
    fn default() -> Self {
        Self {
            rev: 0,
            market: Market::default(),
            store: MapStore::default(),
            root: String::new(),
            loaded: false,
            error: String::new(),
            good: String::new(),
            quality: 2,
            says: vec![],
        }
    }
}

impl EconomyView {
    /// Reads the three files of a project; the ledger starts at day 1.
    pub fn read(&mut self, root: &Path) {
        self.root = root.display().to_string();
        self.loaded = false;
        self.says.clear();
        let dir = root.join("assets/data/market");
        let text = |f: &str| std::fs::read_to_string(dir.join(f));
        let (goods, towns, shops) = match (
            text("goods.json"),
            text("towns.json"),
            text("shops.json"),
        ) {
            (Ok(g), Ok(t), Ok(s)) => (g, t, s),
            _ => {
                self.error = "This project has no market book (assets/data/market/goods.json, towns.json, shops.json).".into();
                return;
            }
        };
        let mut market = Market::default();
        if let Err(e) = market
            .load(&goods, &towns, &shops)
            .and_then(|()| market.check())
        {
            self.error = format!("The market book is wrong: {e}");
            return;
        }
        self.market = market;
        self.error.clear();
        self.loaded = true;
        self.start();
        if self.good.is_empty() || self.market.good(&self.good).is_none() {
            self.good = self
                .market
                .buyers
                .iter()
                .flat_map(|b| b.wants.iter())
                .map(|w| w.good.clone())
                .next()
                .unwrap_or_default();
        }
    }

    fn start(&mut self) {
        self.store = MapStore::default();
        self.market.advance(&mut self.store, 1);
        self.says.clear();
    }

    pub fn today(&self) -> i64 {
        Market::today(&self.store)
    }

    /// The names of the facts the town's tables read.
    pub fn facts(&self) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for t in &self.market.towns {
            for n in &t.need {
                for f in &n.facts {
                    if !out.contains(&f.fact) {
                        out.push(f.fact.clone());
                    }
                }
            }
        }
        out
    }

    pub fn fact_on(&self, name: &str) -> bool {
        Market::fact_value(&self.store, name) > 0.0
    }

    /// Who would buy the good: the ones that want it by name, then the Market scale when it is a basic good.
    pub fn buyers_of(&self, good: &str) -> Vec<String> {
        let basic = self
            .market
            .good(good)
            .is_some_and(|g| g.class == Class::Basic);
        self.market
            .buyers
            .iter()
            .filter(|b| b.wants.iter().any(|w| w.good == good) || (b.any_basic && basic))
            .map(|b| b.id.clone())
            .collect()
    }

    /// The goods a buyer or the scale takes, to choose from.
    pub fn goods_to_choose(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = vec![];
        for g in &self.market.goods {
            if !self.buyers_of(&g.id).is_empty() {
                out.push((g.id.clone(), g.name.clone()));
            }
        }
        out
    }

    fn clean_of(&self, good: &str) -> f32 {
        self.market.good(good).map_or(0.0, |g| g.clean)
    }

    pub fn quality_value(&self) -> f32 {
        QUALITIES[self.quality.min(QUALITIES.len() - 1)].1
    }
}

impl Studio {
    /// The Mercado panel's commands.
    pub fn run_economy(&mut self, c: &EconomyCmd) {
        let root = self.session().map(|s| s.project().root().to_path_buf());
        let v = &mut self.economy;
        match c {
            EconomyCmd::Reload => {
                if let Some(root) = root {
                    v.read(&root);
                }
            }
            EconomyCmd::Reset => v.start(),
            EconomyCmd::Day(n) => {
                let to = v.today() + n;
                v.market.advance(&mut v.store, to);
            }
            EconomyCmd::Fact(name) => {
                if v.fact_on(name) {
                    Market::fact_clear(&mut v.store, name);
                } else {
                    let value = v
                        .market
                        .towns
                        .iter()
                        .flat_map(|t| t.need.iter())
                        .flat_map(|n| n.facts.iter())
                        .filter(|f| f.fact == *name)
                        .map(|f| f.min)
                        .fold(1.0, f32::max);
                    Market::fact_set(&mut v.store, name, value, 1);
                }
            }
            EconomyCmd::Good(id) => v.good = id.clone(),
            EconomyCmd::Quality(i) => v.quality = (*i).min(QUALITIES.len() - 1),
            EconomyCmd::Sell(buyer, n) => {
                let (good, clean, quality) =
                    (v.good.clone(), v.clean_of(&v.good), v.quality_value());
                for _ in 0..*n {
                    let q = v.market.sell(&mut v.store, buyer, &good, clean, quality);
                    v.says.push(q.say());
                }
                let keep = v.says.len().saturating_sub(8);
                v.says.drain(..keep);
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
    if world.resource::<Studio>().economy.root != name {
        let mut studio = world.resource_mut::<Studio>();
        studio.economy.read(&root);
        studio.economy.rev += 1;
    }
}

pub fn plugin(app: &mut App) {
    app.add_systems(Update, refresh);
}

#[derive(Component)]
struct EconomyRoot {
    built: u64,
}

fn cmd(c: EconomyCmd) -> StudioCommand {
    StudioCommand::Economy(c)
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
    command: EconomyCmd,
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
    let rev = world.resource::<Studio>().economy.rev;
    let root = world
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                min_width: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ui::tid("studio.economy.root"),
            Name::new("studio.economy.root"),
            EconomyRoot { built: rev },
            ChildOf(body),
        ))
        .id();
    fill(world, root);
}

fn refresh(world: &mut World) {
    let rev = world.resource::<Studio>().economy.rev;
    let stale: Vec<Entity> = world
        .query::<(Entity, &EconomyRoot)>()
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
        world.entity_mut(root).insert(EconomyRoot { built: rev });
        fill(world, root);
    }
}

fn fill(world: &mut World, root: Entity) {
    world.resource_scope(|world: &mut World, studio: Mut<Studio>| {
        ui::build(world, |c, theme| {
            let v = &studio.economy;
            let scroll = ui::scroll_area(c, root);
            let body = c
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(8.0),
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                        ..default()
                    },
                    ui::tid("studio.economy.body"),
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
                    "Open a project to see its market.",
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
                c.entity(n).insert(Name::new("studio.economy.error"));
                return;
            }
            facts(c, theme, body, v);
            ledger(c, theme, body, v);
            calculator(c, theme, body, v);
        });
    });
}

fn head(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &EconomyView) {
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
        "studio.economy.reload",
        "Read again",
        Some(Icon::Refresh),
        ButtonKind::Ghost,
        EconomyCmd::Reload,
    );
    let wide = ui::button(
        c,
        theme,
        row,
        "studio.economy.maximise",
        "Wide",
        Some(Icon::Maximize),
        None,
        ButtonKind::Ghost,
        StudioCommand::Dock(crate::dock::DockCmd::Maximise),
        true,
    );
    c.entity(wide).insert(Name::new("studio.economy.maximise"));
    if v.loaded {
        btn(
            c,
            theme,
            row,
            "studio.economy.reset",
            "Reset",
            None,
            ButtonKind::Ghost,
            EconomyCmd::Reset,
        );
        btn(
            c,
            theme,
            row,
            "studio.economy.day1",
            "+1 day",
            None,
            ButtonKind::Secondary,
            EconomyCmd::Day(1),
        );
        btn(
            c,
            theme,
            row,
            "studio.economy.day3",
            "+3 days",
            None,
            ButtonKind::Secondary,
            EconomyCmd::Day(3),
        );
        let town = v.market.towns.first().map_or("", |t| t.name.as_str());
        let l = ui::label(
            c,
            theme,
            row,
            TextRole::SmallStrong,
            token::TEXT_SECONDARY,
            format!("{town} · day {}", v.today()),
        );
        c.entity(l).insert(Name::new("studio.economy.day"));
        let pot = Market::town_pot(&v.store, &v.market.town);
        let l = ui::label(
            c,
            theme,
            row,
            TextRole::Small,
            token::TEXT_TERTIARY,
            format!(
                "tax kept by the town {pot:.2}d · burned {:.2}d",
                Market::burned(&v.store)
            ),
        );
        c.entity(l).insert(Name::new("studio.economy.tax"));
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

fn facts(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &EconomyView) {
    section_title(c, theme, parent, "Facts of the day");
    let row = c
        .spawn((
            Node {
                column_gap: Val::Px(6.0),
                row_gap: Val::Px(4.0),
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    for f in v.facts() {
        let on = v.fact_on(&f);
        btn(
            c,
            theme,
            row,
            format!("studio.economy.fact.{f}"),
            &f,
            None,
            if on {
                ButtonKind::Secondary
            } else {
                ButtonKind::Ghost
            },
            EconomyCmd::Fact(f.clone()),
        );
    }
}

fn ledger(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &EconomyView) {
    section_title(c, theme, parent, "Buyers: the purse of the day");
    for b in &v.market.buyers {
        let row = c
            .spawn((
                Node {
                    column_gap: Val::Px(10.0),
                    align_items: AlignItems::Center,
                    ..default()
                },
                Name::new("studio.economy.buyer"),
                ChildOf(parent),
            ))
            .id();
        let name = c
            .spawn((
                Node {
                    width: Val::Px(150.0),
                    flex_shrink: 0.0,
                    ..default()
                },
                ChildOf(row),
            ))
            .id();
        ui::label(
            c,
            theme,
            name,
            TextRole::BodyStrong,
            token::TEXT_PRIMARY,
            b.name.clone(),
        );
        let left = v.market.purse_left(&v.store, &b.id);
        let purse = ui::label(
            c,
            theme,
            row,
            TextRole::Small,
            token::TEXT_SECONDARY,
            format!("{left:.2} / {:.2}d", b.purse),
        );
        c.entity(purse)
            .insert(Name::new(format!("studio.economy.purse.{}", b.id)));
        let held: Vec<String> = b
            .wants
            .iter()
            .filter_map(|w| {
                let n = v.market.held(&v.store, &b.id, &w.good);
                (n > 0.05).then(|| {
                    format!(
                        "{} {n:.1}",
                        v.market
                            .good(&w.good)
                            .map_or(w.good.as_str(), |g| g.name.as_str())
                    )
                })
            })
            .collect();
        if !held.is_empty() {
            ui::label(
                c,
                theme,
                row,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                format!("holds {}", held.join(", ")),
            );
        }
    }
    section_title(c, theme, parent, "Counters: what is on the shelf");
    for k in &v.market.counters {
        let row = c
            .spawn((
                Node {
                    column_gap: Val::Px(10.0),
                    align_items: AlignItems::Center,
                    flex_wrap: FlexWrap::Wrap,
                    ..default()
                },
                Name::new("studio.economy.counter"),
                ChildOf(parent),
            ))
            .id();
        let name = c
            .spawn((
                Node {
                    width: Val::Px(150.0),
                    flex_shrink: 0.0,
                    ..default()
                },
                ChildOf(row),
            ))
            .id();
        ui::label(
            c,
            theme,
            name,
            TextRole::BodyStrong,
            token::TEXT_PRIMARY,
            k.name.clone(),
        );
        let shelf: Vec<String> = k
            .goods
            .iter()
            .map(|s| {
                let name = v
                    .market
                    .good(&s.good)
                    .map_or(s.good.as_str(), |g| g.name.as_str());
                if s.cap == 0 {
                    format!("{name} {:.1}d", s.price)
                } else {
                    format!(
                        "{name} {:.1}d ×{}",
                        s.price,
                        v.market.stock(&v.store, &k.id, &s.good)
                    )
                }
            })
            .collect();
        ui::label(
            c,
            theme,
            row,
            TextRole::Small,
            token::TEXT_SECONDARY,
            shelf.join(" · "),
        );
    }
}

fn calculator(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &EconomyView) {
    section_title(c, theme, parent, "What is it worth today?");
    let goods = v.goods_to_choose();
    let chips = c
        .spawn((
            Node {
                column_gap: Val::Px(4.0),
                row_gap: Val::Px(4.0),
                flex_wrap: FlexWrap::Wrap,
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    for (id, name) in goods.iter().take(80) {
        btn(
            c,
            theme,
            chips,
            format!("studio.economy.good.{id}"),
            name,
            None,
            if *id == v.good {
                ButtonKind::Secondary
            } else {
                ButtonKind::Ghost
            },
            EconomyCmd::Good(id.clone()),
        );
    }
    let q = c
        .spawn((
            Node {
                column_gap: Val::Px(4.0),
                align_items: AlignItems::Center,
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    ui::label(
        c,
        theme,
        q,
        TextRole::Small,
        token::TEXT_TERTIARY,
        "quality",
    );
    for (i, (word, _)) in QUALITIES.iter().enumerate() {
        btn(
            c,
            theme,
            q,
            format!("studio.economy.quality.{word}"),
            word,
            None,
            if v.quality == i {
                ButtonKind::Secondary
            } else {
                ButtonKind::Ghost
            },
            EconomyCmd::Quality(i),
        );
    }
    let clean = v.clean_of(&v.good);
    ui::label(
        c,
        theme,
        parent,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        format!(
            "{} is worth {clean:.2}d clean",
            v.market.good(&v.good).map_or("", |g| g.name.as_str())
        ),
    );
    for id in v.buyers_of(&v.good) {
        let quote = v
            .market
            .quote_sell(&v.store, &id, &v.good, clean, v.quality_value());
        let box_ = c
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(2.0),
                    padding: UiRect::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(theme.color(token::SURFACE_RAISED)),
                Name::new("studio.economy.quote"),
                ChildOf(parent),
            ))
            .id();
        let top = ui::hbox(c, box_, 8.0);
        let who = v
            .market
            .buyer(&id)
            .map_or(id.as_str(), |b| b.name.as_str())
            .to_string();
        ui::label(
            c,
            theme,
            top,
            TextRole::BodyStrong,
            token::TEXT_PRIMARY,
            who,
        );
        let price = if quote.ok() {
            format!("pays {:.2}d, you keep {:.2}d", quote.price, quote.net)
        } else {
            "will not buy".to_string()
        };
        let l = ui::label(
            c,
            theme,
            top,
            TextRole::BodyStrong,
            if quote.ok() {
                token::TEXT_PRIMARY
            } else {
                token::STATUS_WARNING
            },
            price,
        );
        c.entity(l)
            .insert(Name::new(format!("studio.economy.price.{id}")));
        btn(
            c,
            theme,
            top,
            format!("studio.economy.sell1.{id}"),
            "Sell 1",
            None,
            ButtonKind::Ghost,
            EconomyCmd::Sell(id.clone(), 1),
        );
        btn(
            c,
            theme,
            top,
            format!("studio.economy.sell6.{id}"),
            "Sell 6",
            None,
            ButtonKind::Ghost,
            EconomyCmd::Sell(id.clone(), 6),
        );
        if !quote.ok() {
            ui::note(
                c,
                theme,
                box_,
                TextRole::Small,
                token::TEXT_SECONDARY,
                quote.refusal.clone(),
            );
        }
        for line in quote.lines() {
            let l = ui::label(c, theme, box_, TextRole::Small, token::TEXT_SECONDARY, line);
            c.entity(l).insert(Name::new("studio.economy.reason"));
        }
    }
    if !v.says.is_empty() {
        section_title(c, theme, parent, "What the sales said");
        for s in &v.says {
            let l = ui::note(
                c,
                theme,
                parent,
                TextRole::Small,
                token::TEXT_SECONDARY,
                s.clone(),
            );
            c.entity(l).insert(Name::new("studio.economy.said"));
        }
    }
}
