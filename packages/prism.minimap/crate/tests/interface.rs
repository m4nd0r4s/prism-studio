//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with
//! `UPDATE_GOBOI=1` to rewrite it.
use bevy::prelude::*;
use prism_minimap::{Canvas, MapGuide, MapKnown, MapPicture, PinLook, Scene};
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
        places: &[],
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

#[test]
fn a_place_shows_faded_when_heard_of_and_in_colour_when_visited() {
    use prism_minimap::ScenePlace;
    let draw = |state: u8, hovered: bool| {
        // state 0: the player knows nothing of it, so the game gives the map nothing to draw
        let places: Vec<ScenePlace> = if state == 0 { vec![] } else { vec![ScenePlace { at: Vec2::new(20.0, 0.0), kind: "smithy", state, hovered }] };
        let mut canvas = Canvas::new(104);
        Scene {
            picture: &land(),
            centre: Vec2::ZERO,
            turn: 0.0,
            heading: 0.0,
            reach: 50.0,
            dots: &[],
            pins: &[],
            places: &places,
            goal: None,
            route: &[],
            compass: false,
            now: 0.0,
        }
        .draw(&mut canvas);
        canvas
    };
    let (none, heard, visited, hovered) = (draw(0, false), draw(1, false), draw(2, false), draw(2, true));
    let differs = |a: &Canvas, b: &Canvas| a.data.iter().zip(&b.data).filter(|(x, y)| x != y).count();
    assert!(differs(&none, &heard) > 5, "a place heard of is on the map");
    assert!(differs(&heard, &visited) > 5, "and faded until it is visited");
    assert!(differs(&visited, &hovered) > 20, "the pointer frames it");
}

#[test]
fn the_pointer_maps_back_to_the_world() {
    let (radius, reach, turn, centre) = (40.0_f32, 80.0_f32, 0.7_f32, Vec2::new(5.0, -3.0));
    let (s, c) = turn.sin_cos();
    let world = Vec2::new(23.0, 11.0);
    let d = (world - centre) * (radius / reach);
    let texels = Vec2::new(d.x * c - d.y * s, d.x * s + d.y * c);
    let back = prism_minimap::to_world(texels, radius, reach, turn, centre);
    assert!(back.distance(world) < 1e-3, "{back}");
}

#[test]
fn a_map_with_fog_shows_ground_only_where_it_was_seen() {
    let picture = land();
    let mut known = MapKnown::default();
    known.fog = true;
    known.eye = 10.0;
    known.fit(Vec2::splat(-100.0), Vec2::splat(200.0));
    // a square away to the right was seen before: it stays
    known.see(Vec2::new(30.0, 0.0), 6.0);
    let mut canvas = Canvas::new(106);
    Scene {
        picture: &picture,
        centre: Vec2::ZERO,
        turn: 0.0,
        heading: 0.0,
        reach: 50.0,
        dots: &[],
        pins: &[],
        places: &[],
        goal: None,
        route: &[],
        compass: false,
        now: 0.0,
    }
    .draw_known(&mut canvas, &known);
    // in the eye: the ground (the middle is under the arrow of the hero, so look beside it)
    assert_eq!(colour(&canvas, 53 + 5, 53 + 5)[..3], GRASS);
    // seen before and far from the eye: the house
    assert_eq!(colour(&canvas, 53 + 30, 53)[..3], HOUSE);
    // never seen: paper, not grass, not the dark beyond
    let paper = colour(&canvas, 53 - 35, 53 - 35);
    assert_ne!(paper[..3], GRASS);
    assert_eq!(paper[3], 255);
}

#[test]
fn a_wide_map_with_fog_still_shows_the_eye() {
    let picture = land();
    let mut known = MapKnown::default();
    known.fog = true;
    known.fit(Vec2::splat(-100.0), Vec2::splat(200.0));
    let mut canvas = Canvas::new(280);
    Scene {
        picture: &picture,
        centre: Vec2::ZERO,
        turn: 0.0,
        heading: 0.0,
        reach: 230.0,
        dots: &[],
        pins: &[],
        places: &[],
        goal: None,
        route: &[],
        compass: true,
        now: 0.0,
    }
    .draw_known(&mut canvas, &known);
    // 25 m of eye is a dozen texels here: grass beside the hero, paper beyond
    assert_eq!(colour(&canvas, 140 + 6, 140 + 6)[..3], GRASS);
    assert_ne!(colour(&canvas, 140 + 60, 140 + 60)[..3], GRASS);
}
