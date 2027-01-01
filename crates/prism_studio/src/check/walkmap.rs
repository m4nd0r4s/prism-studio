//! The scripted check of **prism.walkmap** (Pavio V3), on the fixture project.
//!
//! The package has no panel: its rules are the ones the game runs, so the check builds a small town in memory (a square of streets with a house in the middle) and proves:
//!
//! * a body **slides** along a wall and never goes through it, whatever the step;
//! * a **route** goes round the block by the streets, and for free ends it is exactly the path of the streets alone (the paths the game had before the package);
//! * a start or an end **inside a wall** is moved to the closest free spot, so a post put against a wall can still be reached;
//! * a **scene object** with a `WalkBlock` is an obstacle while it lives, moves with its transform (turn and scale count) and leaves the map when it is despawned, while an obstacle put by hand stays.
//!
//! `PRISM_STUDIO_CHECK_ONLY=walkmap` runs it alone.

use std::path::Path;

use prism_walkmap::{Blocker, Obstacles, Streets, WalkAccess, WalkBlock, WalkMap, collect_blocks};

use super::*;

/// A square of streets 20 m a side with a house in the middle of it.
fn town() -> WalkMap {
    let streets = Streets::new(
        vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]],
        vec![vec![1], vec![0, 2], vec![1, 3], vec![2]],
    );
    WalkMap::new(
        Obstacles::new(
            vec![Blocker {
                x: 10.0,
                z: 10.0,
                turn: 0.4,
                width: 6.0,
                depth: 4.0,
            }],
            100.0,
        ),
        streets,
    )
}

pub fn run(p: &mut Prog, _shots: &Option<PathBuf>, _root: &Path) {
    p.act(
        2,
        "V3: a body slides along the wall and never goes through",
        |_, r| {
            let m = town();
            let mut at = [10.0, 3.0];
            let mut inside = false;
            for _ in 0..400 {
                at = m.step(at, [0.0, 0.08], 0.3);
                inside |= !m.is_free(at[0], at[1], 0.28);
            }
            r.ok(!inside, "no step ever put the body in the wall");
            r.ok(at[1] > 14.0, format!("it went round and on ({at:?})"));
            let far = m.step([10.0, 3.0], [0.0, 40.0], 0.3);
            r.ok(
                m.is_free(far[0], far[1], 0.28),
                format!("a huge step does not tunnel ({far:?})"),
            );
        },
    );
    p.act(
        2,
        "V3: a route goes round the block by the streets",
        |_, r| {
            let m = town();
            let route = m.route([0.0, -1.0], [0.0, 21.0], 0.3);
            r.ok(
                route.len() == 6 && route[2] == [20.0, 0.0],
                format!("six points through the far corner ({route:?})"),
            );
            r.ok(
                (WalkMap::length(&route) - 62.0).abs() < 0.01,
                format!("62 metres ({})", WalkMap::length(&route)),
            );
            r.ok(
                route == m.streets.path([0.0, -1.0], [0.0, 21.0]),
                "the same as the streets alone: the paths of before",
            );
        },
    );
    p.act(2, "V3: an end in a wall is moved out", |_, r| {
        let m = town();
        let route = m.route([0.0, -1.0], [10.0, 10.0], 0.3);
        let end = *route.last().unwrap();
        r.ok(
            m.is_free(end[0], end[1], 0.3),
            format!("the route ends where a body can stand ({end:?})"),
        );
        r.ok(
            (end[0] - 10.0).hypot(end[1] - 10.0) < 4.0,
            "and it is the closest free spot, not far",
        );
        let start = m.route([10.0, 10.0], [0.0, 21.0], 0.3);
        r.ok(
            m.is_free(start[0][0], start[0][1], 0.3),
            "a start in the wall is moved out too",
        );
        let none = WalkMap::default().route([0.0, 0.0], [5.0, 5.0], 0.3);
        r.ok(
            none == vec![[0.0, 0.0], [5.0, 5.0]],
            "with no streets near the way is straight",
        );
    });
    p.act(
        2,
        "V3: a scene object is an obstacle while it lives",
        |w, r| {
            w.insert_resource(WalkAccess(|world| {
                world.resource_mut::<WalkMap>().into_inner()
            }));
            w.insert_resource(town());
            let by_hand = w.resource::<WalkMap>().obstacles.len();
            let stall = w
                .spawn((
                    Transform::from_xyz(5.0, 0.0, 15.0),
                    GlobalTransform::from_xyz(5.0, 0.0, 15.0),
                    WalkBlock {
                        width: 3.0,
                        depth: 1.0,
                    },
                ))
                .id();
            collect_blocks(w);
            r.ok(
                w.resource::<WalkMap>().obstacles.len() == by_hand + 1,
                "the stall is in the map",
            );
            r.ok(
                !w.resource::<WalkMap>().is_free(5.0, 15.0, 0.3),
                "nobody stands in the stall",
            );
            w.entity_mut(stall)
                .insert(GlobalTransform::from_xyz(5.0, 0.0, 30.0));
            collect_blocks(w);
            r.ok(
                w.resource::<WalkMap>().is_free(5.0, 15.0, 0.3)
                    && !w.resource::<WalkMap>().is_free(5.0, 30.0, 0.3),
                "it moves with its transform",
            );
            w.entity_mut(stall).despawn();
            collect_blocks(w);
            r.ok(
                w.resource::<WalkMap>().obstacles.len() == by_hand
                    && w.resource::<WalkMap>().is_free(5.0, 30.0, 0.3),
                "gone with its entity",
            );
            r.ok(
                !w.resource::<WalkMap>().is_free(10.0, 10.0, 0.3),
                "the house put by hand is still there",
            );
        },
    );
}
