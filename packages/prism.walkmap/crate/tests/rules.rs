//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with `UPDATE_GOBOI=1` to rewrite it.
//! The rest are the rules of the package: a body slides and never goes through, a route goes round the block, an end inside a wall is moved out, a scene object is an obstacle while it lives.
use prism_walkmap::{Blocker, Obstacles, Streets, WalkAccess, WalkBlock, WalkMap, collect_blocks};
use std::path::Path;

use bevy::prelude::*;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_walkmap::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test rules");
}

/// A square of streets 20 m a side with a house in the middle of it.
fn map() -> WalkMap {
    let streets = Streets::new(vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]], vec![vec![1], vec![0, 2], vec![1, 3], vec![2]]);
    WalkMap::new(Obstacles::new(vec![Blocker { x: 10.0, z: 10.0, turn: 0.4, width: 6.0, depth: 4.0 }], 100.0), streets)
}

#[test]
fn a_body_slides_along_the_wall_and_never_goes_through() {
    let m = map();
    let mut at = [10.0, 3.0];
    for _ in 0..400 {
        at = m.step(at, [0.0, 0.08], 0.3);
        assert!(m.is_free(at[0], at[1], 0.28), "{at:?}");
    }
    assert!(at[1] > 14.0, "went round and on: {at:?}");
}

#[test]
fn a_route_goes_round_the_block_by_the_streets() {
    let m = map();
    let route = m.route([0.0, -1.0], [0.0, 21.0], 0.3);
    assert_eq!(route.len(), 6);
    assert_eq!(route[2], [20.0, 0.0]);
    assert!((WalkMap::length(&route) - 62.0).abs() < 0.01, "{}", WalkMap::length(&route));
}

#[test]
fn an_end_free_is_kept_exactly_and_an_end_in_a_wall_is_moved_out() {
    let m = map();
    // both free: the same as the streets alone
    assert_eq!(m.route([0.0, -1.0], [0.0, 21.0], 0.3), m.streets.path([0.0, -1.0], [0.0, 21.0]));
    // the end is inside the house: the route ends at the closest free spot
    let route = m.route([0.0, -1.0], [10.0, 10.0], 0.3);
    let end = *route.last().unwrap();
    assert!(m.is_free(end[0], end[1], 0.3), "{end:?}");
    assert!((end[0] - 10.0).hypot(end[1] - 10.0) < 4.0, "the closest free spot, not far: {end:?}");
}

#[test]
fn no_streets_near_means_straight() {
    let m = WalkMap::default();
    assert_eq!(m.route([0.0, 0.0], [30.0, 40.0], 0.3), vec![[0.0, 0.0], [30.0, 40.0]]);
}

fn world() -> World {
    let mut w = World::new();
    w.insert_resource(WalkMap::default());
    w.insert_resource(WalkAccess(|w| w.resource_mut::<WalkMap>().into_inner()));
    w
}

fn put(w: &mut World, at: Vec3, yaw: f32, block: WalkBlock) -> Entity {
    w.spawn((block, GlobalTransform::from(Transform::from_translation(at).with_rotation(Quat::from_rotation_y(yaw))))).id()
}

#[test]
fn a_scene_object_is_an_obstacle_while_it_lives_and_moves_with_it() {
    let mut w = world();
    let stall = put(&mut w, Vec3::new(5.0, 0.0, 5.0), 0.0, WalkBlock { width: 2.0, depth: 1.0 });
    collect_blocks(&mut w);
    assert!(!w.resource::<WalkMap>().is_free(5.0, 5.0, 0.3), "the stall is solid");
    assert_eq!(w.resource::<WalkMap>().obstacles.len(), 1);
    // nothing changed: nothing put twice
    collect_blocks(&mut w);
    assert_eq!(w.resource::<WalkMap>().obstacles.len(), 1);
    // it moves: the old place is free, the new one is solid
    w.entity_mut(stall).insert(GlobalTransform::from(Transform::from_xyz(15.0, 0.0, 5.0)));
    collect_blocks(&mut w);
    assert!(w.resource::<WalkMap>().is_free(5.0, 5.0, 0.3) && !w.resource::<WalkMap>().is_free(15.0, 5.0, 0.3));
    assert_eq!(w.resource::<WalkMap>().obstacles.len(), 1);
    // it goes: the ground is free again
    w.entity_mut(stall).despawn();
    collect_blocks(&mut w);
    assert!(w.resource::<WalkMap>().is_free(15.0, 5.0, 0.3));
    assert_eq!(w.resource::<WalkMap>().obstacles.len(), 0);
}

#[test]
fn a_scene_object_keeps_its_turn_and_scale() {
    let mut w = world();
    // 8 m long and 1 m deep once scaled, turned a quarter: long the other way
    w.spawn((WalkBlock { width: 4.0, depth: 1.0 }, GlobalTransform::from(Transform::from_xyz(0.0, 0.0, 0.0).with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)).with_scale(Vec3::new(2.0, 1.0, 1.0)))));
    collect_blocks(&mut w);
    let m = w.resource::<WalkMap>();
    assert!(!m.is_free(0.0, 3.5, 0.1), "long along z after the quarter turn");
    assert!(m.is_free(3.5, 0.0, 0.1), "not along x any more");
}

#[test]
fn objects_and_hand_put_obstacles_live_together() {
    let mut w = world();
    w.resource_mut::<WalkMap>().obstacles.put(Blocker { x: 50.0, z: 50.0, turn: 0.0, width: 2.0, depth: 2.0 });
    let a = put(&mut w, Vec3::new(5.0, 0.0, 5.0), 0.0, WalkBlock::default());
    collect_blocks(&mut w);
    w.entity_mut(a).despawn();
    collect_blocks(&mut w);
    assert!(!w.resource::<WalkMap>().is_free(50.0, 50.0, 0.3), "the one put by hand stays");
    assert_eq!(w.resource::<WalkMap>().obstacles.len(), 1);
}
