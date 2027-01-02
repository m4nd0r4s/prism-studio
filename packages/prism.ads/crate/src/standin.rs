//! The ad of a computer: a dark screen that says it is one, with the rules of the real thing (it has
//! to be fetched, the game stands still behind it, the reward needs the whole time).
#![cfg_attr(target_os = "android", allow(dead_code))]
use bevy::prelude::*;
#[allow(deprecated)] // what a press is until Bevy drops it
use bevy::ui::DeprecatedInteraction;

use crate::{Ads, Kind};

/// Seconds until an ad is there, and the seconds of a rewarded one.
const FETCH: f64 = 1.0;
const LENGTH: f64 = 5.0;
const BANNER: f32 = 60.0;

#[derive(Debug, Default)]
pub struct StandIn {
    now: f64,
    started: Option<f64>,
    /// When the ad of each kind is there.
    ready: [Option<f64>; 2],
    wanted: [bool; 2],
    showing: Option<(Kind, f64)>,
    /// It was this system that stopped the clock.
    stopped: bool,
    result: [&'static str; 2],
    pub banner: Option<bool>,
}

impl StandIn {
    fn on() -> bool {
        cfg!(debug_assertions)
    }

    pub fn start(&mut self) {
        if Self::on() && self.started.is_none() {
            self.started = Some(self.now);
            for (i, wanted) in self.wanted.into_iter().enumerate() {
                self.ready[i] = wanted.then_some(self.now + 2.0 * FETCH);
            }
        }
    }

    pub fn state(&self) -> i32 {
        match self.started {
            None => 0,
            Some(t) if self.now < t + FETCH => 1,
            Some(_) => 2,
        }
    }

    pub fn prepare(&mut self, kind: Kind) {
        let i = kind as usize;
        self.wanted[i] = true;
        if self.started.is_some() && self.ready[i].is_none() {
            self.ready[i] = Some(self.now + FETCH);
        }
    }

    pub fn is_ready(&self, kind: Kind) -> bool {
        self.showing.is_none() && self.state() == 2 && self.ready[kind as usize].is_some_and(|t| self.now >= t)
    }

    pub fn show(&mut self, kind: Kind) -> bool {
        let ready = self.is_ready(kind);
        if ready {
            self.showing = Some((kind, self.now));
            self.result[kind as usize] = "";
        }
        ready
    }

    pub fn is_showing(&self) -> bool {
        self.showing.is_some()
    }

    pub fn result(&mut self, kind: Kind) -> String {
        std::mem::take(&mut self.result[kind as usize]).to_string()
    }

    pub fn banner_height(&self) -> f64 {
        if self.banner.is_some() && self.state() == 2 { f64::from(BANNER) } else { 0.0 }
    }

    /// Seconds that are left of a rewarded ad.
    fn left(&self) -> f64 {
        match self.showing {
            Some((Kind::Rewarded, from)) => (from + LENGTH - self.now).max(0.0),
            _ => 0.0,
        }
    }

    fn close(&mut self) {
        let watched = self.left() == 0.0;
        if let Some((kind, _)) = self.showing.take() {
            self.result[kind as usize] = if kind == Kind::Rewarded && watched { "rewarded" } else { "closed" };
            self.ready[kind as usize] = Some(self.now + FETCH);
        }
    }
}

#[derive(Component)]
pub struct Screen;
#[derive(Component)]
pub struct Close;
#[derive(Component)]
pub struct Banner(bool);

#[allow(deprecated)]
pub fn tick(
    mut ads: ResMut<Ads>,
    real: Res<Time<Real>>,
    mut game: ResMut<Time<Virtual>>,
    close: Query<&DeprecatedInteraction, (With<Close>, Changed<DeprecatedInteraction>)>,
) {
    let s = &mut ads.standin;
    s.now = real.elapsed_secs_f64();
    if close.iter().any(|i| *i == DeprecatedInteraction::Pressed) {
        s.close();
    }
    // a real ad is another app: the game behind it stands still
    if s.is_showing() && !s.stopped && !game.is_paused() {
        game.pause();
        s.stopped = true;
    } else if !s.is_showing() && s.stopped {
        game.unpause();
        s.stopped = false;
    }
}

fn words(text: &str, size: f32) -> impl Bundle {
    (Text::new(text), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(Color::WHITE))
}

#[allow(deprecated)]
pub fn draw(
    mut commands: Commands,
    ads: Res<Ads>,
    screen: Query<Entity, With<Screen>>,
    close: Query<&Children, With<Close>>,
    banner: Query<(Entity, &Banner)>,
    mut texts: Query<&mut Text>,
) {
    let s = &ads.standin;
    match (s.showing, screen.single().ok()) {
        (Some((kind, _)), None) => {
            let what = if kind == Kind::Rewarded { "TEST AD (rewarded)" } else { "TEST AD (interstitial)" };
            commands
                .spawn((
                    Screen,
                    // what is behind it gets no press
                    DeprecatedInteraction::default(),
                    Node {
                        position_type: PositionType::Absolute,
                        width: percent(100),
                        height: percent(100),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(24),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.06, 0.07, 0.1)),
                    GlobalZIndex(10_000),
                ))
                .with_children(|p| {
                    p.spawn(words(what, 32.0));
                    p.spawn(words("On a phone a real one is here.", 16.0));
                    p.spawn((
                        Close,
                        DeprecatedInteraction::default(),
                        Node { padding: UiRect::axes(px(24), px(12)), border_radius: BorderRadius::all(px(8)), ..default() },
                        BackgroundColor(Color::srgb(0.2, 0.35, 0.7)),
                    ))
                    .with_child(words("Close", 20.0));
                });
        }
        (None, Some(e)) => commands.entity(e).despawn(),
        _ => {}
    }
    if let Some(mut text) = close.single().ok().and_then(|c| texts.get_mut(*c.first()?).ok()) {
        let left = s.left().ceil();
        let say = if left > 0.0 { format!("Close without the reward ({left} s)") } else { "Close".into() };
        if text.0 != say {
            text.0 = say;
        }
    }
    let want = s.banner.filter(|_| s.banner_height() > 0.0);
    let have = banner.single().ok();
    if want != have.map(|(_, b)| b.0) {
        if let Some((e, _)) = have {
            commands.entity(e).despawn();
        }
        if let Some(top) = want {
            commands
                .spawn((
                    Banner(top),
                    Node {
                        position_type: PositionType::Absolute,
                        left: percent(25),
                        width: percent(50),
                        height: px(BANNER),
                        top: if top { px(0) } else { auto() },
                        bottom: if top { auto() } else { px(0) },
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.06, 0.07, 0.1)),
                    GlobalZIndex(9_000),
                ))
                .with_child(words("TEST AD (banner)", 18.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready(kind: Kind) -> StandIn {
        let mut s = StandIn::default();
        s.prepare(kind);
        assert!(!s.show(kind), "nothing before `start`");
        s.start();
        assert_eq!(s.state(), 1);
        s.now = 2.0 * FETCH;
        assert!(s.is_ready(kind));
        s
    }

    #[test]
    fn the_reward_needs_the_whole_ad_and_is_said_once() {
        let mut s = ready(Kind::Rewarded);
        assert!(s.show(Kind::Rewarded) && !s.is_ready(Kind::Rewarded));
        s.now += LENGTH * 0.5;
        s.close();
        assert_eq!(s.result(Kind::Rewarded), "closed");
        s.now += FETCH;
        assert!(s.show(Kind::Rewarded), "the next one came by itself");
        s.now += LENGTH;
        s.close();
        assert_eq!(s.result(Kind::Rewarded), "rewarded");
        assert_eq!(s.result(Kind::Rewarded), "");
    }

    #[test]
    fn the_game_stands_still_behind_the_ad() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).init_resource::<Ads>().add_systems(Update, (tick, draw).chain());
        app.update();
        app.world_mut().resource_mut::<Ads>().standin.showing = Some((Kind::Interstitial, 0.0));
        app.update();
        assert!(app.world().resource::<Time<Virtual>>().is_paused());
        assert_eq!(app.world_mut().query::<&Screen>().iter(app.world()).count(), 1);
        app.world_mut().resource_mut::<Ads>().standin.close();
        app.update();
        assert!(!app.world().resource::<Time<Virtual>>().is_paused());
        assert_eq!(app.world_mut().query::<&Screen>().iter(app.world()).count(), 0);
    }
}
