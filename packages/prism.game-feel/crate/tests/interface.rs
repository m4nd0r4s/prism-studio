//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with
//! `UPDATE_GOBOI=1` to rewrite it.
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_game_feel::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test interface");
}

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use prism_game_feel::{FloatingNumber, HitStop, PuffBit};
use std::time::Duration;

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevy_gobo::GoboPlugin, prism_game_feel::PrismPackagePlugin));
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(10)));
    app.update();
    app
}

#[test]
fn the_plugin_registers_the_module() {
    let app = app();
    assert!(app.world().contains_resource::<HitStop>());
    assert!(interface_has("fn hitstop(seconds: float, speed: float)"));
}

fn interface_has(line: &str) -> bool {
    prism_game_feel::interface().contains(line)
}

#[test]
fn hitstop_slows_game_time_then_gives_it_back() {
    let mut app = app();
    app.world_mut().resource_mut::<HitStop>().kick(0.05, 0.0);
    app.update();
    assert_eq!(app.world().resource::<Time<Virtual>>().relative_speed(), 0.0);
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(app.world().resource::<Time<Virtual>>().relative_speed(), 0.0, "still within 50 ms");
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(app.world().resource::<Time<Virtual>>().relative_speed(), 1.0, "back to normal speed");
    assert!(app.world().resource::<HitStop>().left <= 0.0);
}

#[test]
fn a_shorter_kick_does_not_cut_a_longer_stop_and_the_slower_speed_wins() {
    let mut h = HitStop::default();
    h.kick(0.2, 0.1);
    h.kick(0.05, 0.0);
    assert_eq!(h.left, 0.2);
    assert_eq!(h.speed, 0.0);
}

#[test]
fn numbers_rise_and_go() {
    let mut app = app();
    let e = prism_game_feel::spawn_number(app.world_mut(), Vec3::ZERO, "12".into(), Color::WHITE);
    for _ in 0..5 {
        app.update();
    }
    let y = app.world().get::<Transform>(e).unwrap().translation.y;
    assert!(y > 0.0, "it rose ({y})");
    for _ in 0..100 {
        app.update();
    }
    assert!(app.world().get_entity(e).is_err(), "it is gone after its life");
    let left = app.world_mut().query::<&FloatingNumber>().iter(app.world()).count();
    assert_eq!(left, 0);
}

#[test]
fn a_puff_spawns_its_bits_and_they_fade_away() {
    let mut app = app();
    prism_game_feel::spawn_puff(app.world_mut(), Vec3::ZERO, Color::WHITE, 12, 30.0, 2.0);
    let n = app.world_mut().query::<&PuffBit>().iter(app.world()).count();
    assert_eq!(n, 12);
    for _ in 0..100 {
        app.update();
    }
    let n = app.world_mut().query::<&PuffBit>().iter(app.world()).count();
    assert_eq!(n, 0);
}
