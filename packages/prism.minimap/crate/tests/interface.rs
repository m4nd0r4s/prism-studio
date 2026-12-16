//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with
//! `UPDATE_GOBOI=1` to rewrite it.
use bevy::prelude::*;
use prism_minimap::{Canvas, MapGuide, MapPicture, PinLook, Scene};
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_minimap::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(
        have, want,
        "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test interface"
    );
}

const GRASS: [u8; 3] = [10, 200, 10];
const HOUSE: [u8; 3] = [200, 10, 10];

fn land() -> MapPicture {
    let mut land = MapPicture {
        width: 200,
        height: 200,
        corner: Vec2::splat(-100.0),
        texels_per_metre: 1.0,
        colours: vec![GRASS; 40_000],
    };
    land.rectangle(Vec2::new(30.0, 0.0), Vec2::splat(12.0), 0.4, HOUSE);
    land
}

fn colour(canvas: &Canvas, x: i32, y: i32) -> [u8; 4] {
    let at = ((y * canvas.side + x) * 4) as usize;
    canvas.data[at..at + 4].try_into().unwrap()
}

fn drawn(turn: f32, goal: Option<Vec2>, pins: &[(Vec2, PinLook)]) -> Canvas {
    let mut canvas = Canvas::new(106);
    Scene {
        picture: &land(),
        centre: Vec2::ZERO,
        turn,
        heading: 0.0,
        reach: 50.0,
        dots: &[],
        pins,
        goal,
        route: &[],
        compass: false,
        now: 0.0,
    }
    .draw(&mut canvas);
    canvas
}

#[test]
fn it_is_round_and_turns_with_the_camera() {
    let straight = drawn(0.0, None, &[]);
    assert_eq!(colour(&straight, 0, 0)[3], 0);
    assert_eq!(colour(&straight, 53 + 30, 53)[..3], HOUSE);
    // a quarter of a turn: the camera looks from +x, so what was to the right comes down
    let turned = drawn(std::f32::consts::FRAC_PI_2, None, &[]);
    assert_eq!(colour(&turned, 53, 53 + 30)[..3], HOUSE);
    assert_eq!(colour(&turned, 53 + 30, 53)[..3], GRASS);
}

#[test]
fn a_far_goal_waits_on_the_rim_and_a_far_pin_does_not_show() {
    let plain = drawn(0.0, None, &[]);
    let far = drawn(
        0.0,
        Some(Vec2::new(0.0, 900.0)),
        &[(Vec2::new(-900.0, 0.0), PinLook::Foe)],
    );
    assert_ne!(colour(&plain, 53, 98), colour(&far, 53, 98));
    assert_eq!(colour(&plain, 10, 53), colour(&far, 10, 53));
}

#[test]
fn the_distance_follows_the_route() {
    let goal = Some(Vec3::new(30.0, 0.0, 40.0));
    let straight = MapGuide {
        goal,
        route: vec![],
        ..default()
    };
    let around = MapGuide {
        goal,
        route: vec![Vec2::ZERO, Vec2::new(30.0, 0.0), Vec2::new(30.0, 40.0)],
        ..default()
    };
    assert_eq!(
        (straight.distance(Vec3::ZERO), around.distance(Vec3::ZERO)),
        (50.0, 70.0)
    );
}

#[test]
fn the_trail_stands_still_while_one_walks() {
    let guide = |from: f32| MapGuide {
        goal: Some(Vec3::new(30.0, 0.0, 40.0)),
        route: vec![Vec2::new(from, 0.0), Vec2::new(30.0, 0.0), Vec2::new(30.0, 40.0)],
        ..default()
    };
    let (before, after) = (guide(0.0).trail(2.0, 10.0), guide(1.0).trail(2.0, 10.0));
    assert!(before.len() == 6 && before[0].distance(Vec2::ZERO) < 1e-3);
    assert!(after[0].distance(before[1]) < 1e-3);
}
