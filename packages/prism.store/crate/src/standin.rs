//! The store of a computer: a sheet that says it is one, with the rules of the real thing. What was
//! bought is in the player's preferences, so that the next start can be tried too.
#![cfg_attr(target_os = "android", allow(dead_code))]
use bevy::prelude::*;
#[allow(deprecated)] // what a press is until Bevy drops it
use bevy::ui::DeprecatedInteraction;
use bevy_gobo::{GoboSave, SaveValue};

use crate::{Goods, Store};

/// Seconds until the store answers.
const ANSWER: f64 = 1.0;
/// The preference with the ids, with commas.
const KEPT: &str = "prefs.store.trial";

#[derive(Debug, Default)]
pub struct StandIn {
    now: f64,
    started: Option<f64>,
    sheet: Option<Goods>,
    /// Paid for: what is kept, and what was not given yet (with a `*`).
    have: Vec<String>,
    changed: bool,
    /// It was this package that stopped the clock.
    stopped: bool,
    result: &'static str,
}

/// How the player leaves the sheet.
#[derive(Component, Clone, Copy, PartialEq, Debug)]
pub enum Choice {
    Buy,
    Later,
    Cancel,
}

fn name(g: &Goods) -> String {
    format!("{}{}", g.id, if g.used { "*" } else { "" })
}

impl StandIn {
    fn begin(&mut self, had: &str) {
        if cfg!(debug_assertions) && self.started.is_none() {
            self.started = Some(self.now);
            self.have = had.split(',').filter(|s| !s.is_empty()).map(String::from).collect();
        }
    }

    pub fn state(&self) -> i32 {
        match self.started {
            None => 0,
            Some(t) if self.now < t + ANSWER => 1,
            Some(_) => 2,
        }
    }

    pub fn buy(&mut self, goods: Goods) -> bool {
        let can = self.state() == 2 && self.sheet.is_none() && !self.have.contains(&name(&goods));
        if can {
            self.sheet = Some(goods);
            self.result = "";
        }
        can
    }

    pub fn is_open(&self) -> bool {
        self.sheet.is_some()
    }

    pub fn result(&mut self) -> String {
        std::mem::take(&mut self.result).to_string()
    }

    pub fn owns(&self, id: &str) -> bool {
        self.have.iter().any(|h| h == id)
    }

    pub fn paid(&self) -> String {
        if self.state() != 2 {
            return String::new();
        }
        self.have.iter().find_map(|h| h.strip_suffix('*')).unwrap_or_default().to_string()
    }

    pub fn given(&mut self, id: &str) {
        self.have.retain(|h| h.strip_suffix('*') != Some(id));
        self.changed = true;
    }

    pub fn forget(&mut self) {
        self.have.clear();
        self.changed = true;
    }

    fn close(&mut self, how: Choice) {
        let Some(goods) = self.sheet.take() else { return };
        self.result = match how {
            Choice::Buy => {
                self.have.push(name(&goods));
                self.changed = true;
                "bought"
            }
            Choice::Later => "pending",
            Choice::Cancel => "cancelled",
        };
    }
}

pub fn start(world: &mut World) {
    let had = world.get_resource::<GoboSave>().map(|s| s.get_string(KEPT, "")).unwrap_or_default();
    world.resource_mut::<Store>().standin.begin(&had);
}

/// Writes down what was bought.
pub fn keep(mut store: ResMut<Store>, save: Option<ResMut<GoboSave>>) {
    if store.standin.changed {
        store.standin.changed = false;
        if let Some(mut save) = save {
            save.set(KEPT, SaveValue::Str(store.standin.have.join(",")));
        }
    }
}

#[derive(Component)]
pub struct Sheet;

#[allow(deprecated)]
pub fn tick(
    mut store: ResMut<Store>,
    real: Res<Time<Real>>,
    mut game: ResMut<Time<Virtual>>,
    choice: Query<(&DeprecatedInteraction, &Choice), Changed<DeprecatedInteraction>>,
) {
    let s = &mut store.standin;
    s.now = real.elapsed_secs_f64();
    if let Some((_, how)) = choice.iter().find(|(i, _)| **i == DeprecatedInteraction::Pressed) {
        s.close(*how);
    }
    // the real sheet is another app: the game behind it stands still
    if s.is_open() && !s.stopped && !game.is_paused() {
        game.pause();
        s.stopped = true;
    } else if !s.is_open() && s.stopped {
        game.unpause();
        s.stopped = false;
    }
}

fn words(text: impl Into<String>, size: f32) -> impl Bundle {
    (Text::new(text), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(Color::WHITE))
}

#[allow(deprecated)]
pub fn draw(mut commands: Commands, store: Res<Store>, sheet: Query<Entity, With<Sheet>>) {
    let goods = match (&store.standin.sheet, sheet.single().ok()) {
        (Some(goods), None) => goods,
        (None, Some(e)) => return commands.entity(e).despawn(),
        _ => return,
    };
    commands
        .spawn((
            Sheet,
            // what is behind it gets no press
            DeprecatedInteraction::default(),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::End,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
            GlobalZIndex(10_000),
        ))
        .with_children(|p| {
            p.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(14),
                    padding: UiRect::all(px(26)),
                    width: px(440),
                    max_width: percent(100),
                    border_radius: BorderRadius::top(px(16)),
                    ..default()
                },
                BackgroundColor(Color::srgb(0.1, 0.11, 0.15)),
            ))
            .with_children(|p| {
                p.spawn(words("TEST PURCHASE: no money is taken", 14.0));
                p.spawn(words(format!("{}   {}", goods.id, goods.price), 26.0));
                let blue = Color::srgb(0.2, 0.35, 0.7);
                let grey = Color::srgb(0.22, 0.24, 0.3);
                for (how, text, color) in
                    [(Choice::Buy, "Buy", blue), (Choice::Later, "Pay later in a shop", grey), (Choice::Cancel, "Cancel", grey)]
                {
                    p.spawn((
                        how,
                        DeprecatedInteraction::default(),
                        Node { padding: UiRect::axes(px(20), px(12)), justify_content: JustifyContent::Center, border_radius: BorderRadius::all(px(8)), ..default() },
                        BackgroundColor(color),
                    ))
                    .with_child(words(text, 18.0));
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn goods(id: &str, used: bool) -> Goods {
        Goods { id: id.into(), used, price: "1.99".into() }
    }

    fn ready(had: &str) -> StandIn {
        let mut s = StandIn::default();
        assert!(!s.buy(goods("no_ads", false)), "nothing before `start`");
        s.begin(had);
        assert_eq!((s.state(), s.paid()), (1, String::new()));
        s.now = ANSWER;
        s
    }

    #[test]
    fn what_is_kept_is_bought_once() {
        let mut s = ready("");
        for (how, end, owns) in [(Choice::Cancel, "cancelled", false), (Choice::Later, "pending", false), (Choice::Buy, "bought", true)] {
            assert!(s.buy(goods("no_ads", false)) && s.is_open());
            s.close(how);
            assert_eq!((s.result().as_str(), s.owns("no_ads")), (end, owns));
            assert_eq!(s.result(), "", "said once");
        }
        assert!(!s.buy(goods("no_ads", false)));
        assert_eq!(s.paid(), "", "there is nothing to give");
    }

    #[test]
    fn what_is_used_up_waits_until_it_is_given() {
        let mut s = ready("");
        assert!(s.buy(goods("coins", true)));
        s.close(Choice::Buy);
        // the game was closed before it gave the coins
        let mut s = ready(&s.have.join(","));
        assert_eq!(s.paid(), "coins");
        assert!(!s.owns("coins") && !s.buy(goods("coins", true)), "not twice before it is given");
        s.given("coins");
        assert_eq!(s.paid(), "");
        assert!(s.buy(goods("coins", true)));
    }

    #[test]
    fn the_game_stands_still_behind_the_sheet() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).init_resource::<Store>().add_systems(Update, (tick, draw).chain());
        app.update();
        app.world_mut().resource_mut::<Store>().standin.sheet = Some(goods("no_ads", false));
        app.update();
        assert!(app.world().resource::<Time<Virtual>>().is_paused());
        assert_eq!(app.world_mut().query::<&Choice>().iter(app.world()).count(), 3);
        app.world_mut().resource_mut::<Store>().standin.close(Choice::Cancel);
        app.update();
        assert!(!app.world().resource::<Time<Virtual>>().is_paused());
        assert_eq!(app.world_mut().query::<&Choice>().iter(app.world()).count(), 0);
    }
}
